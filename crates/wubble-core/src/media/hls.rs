//! HLS playlists: a master playlist's variants and a media playlist's segments, read by a small
//! parser of exactly the tags used here ([`lines`], RFC 8216). The rules follow RFC 8216 and hls.js
//! (video-dev/hls.js, Apache-2.0; rules ported, no code copied): an `EXT-X-KEY` and an
//! `EXT-X-MAP` hold for every later segment until the next one (section 4.3.2.4/4.3.2.5;
//! hls.js `m3u8-parser.ts`), a `BYTERANGE` without an offset starts where the previous
//! segment's range ended (4.3.2.2), and an AES-128 key without an `IV` uses the segment's
//! media sequence number as a big-endian 128-bit IV (5.2; hls.js `level-key.ts`
//! `createInitializationVector`).
//!
//! DRM is refused, never handled: `METHOD=SAMPLE-AES` / `SAMPLE-AES-CTR` / anything not
//! `AES-128`, or a `KEYFORMAT` other than `identity` (FairPlay `com.apple.streamingkeydelivery`,
//! Widevine and PlayReady `urn:uuid:...`), on a segment or as a master's `EXT-X-SESSION-KEY`,
//! makes the stream [`Refusal::Protected`]. Plain `AES-128` with the `identity` key format is
//! ordinary transport encryption: each segment's [`AesKey`] (key URI and IV) is planned here, the
//! host fetches the key and decrypts with BoringSSL (AES-128-CBC, PKCS#7); no cipher lives in
//! this crate.
//!
//! Subtitle renditions (`EXT-X-MEDIA:TYPE=SUBTITLES` with a `URI`: a playlist of WebVTT
//! segments) are variants of [`Track::Subtitle`] with their `LANGUAGE` and `NAME`; closed
//! captions inside the video (`CLOSED-CAPTIONS`, no playlist) are not files and are left out.

use super::{
    AesKey, ByteRange, Container, Plan, Refusal, Resolve, Segment, Source, Track, Variant, join,
};

/// What a playlist turned out to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// A master playlist's variants (each a media playlist to fetch later).
    Master(Vec<Variant>),
    /// A media playlist, already expanded.
    Media(Plan),
}

/// One playlist line that matters: a tag with its value, or a URI.
#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    Tag(&'a str, &'a str),
    Uri(&'a str),
}

/// A playlist's lines: `#EXTM3U` first, then tags (`#EXT-X-NAME:value`) and URIs; comments and
/// blank lines are dropped. `None` when it is not a playlist.
fn lines(text: &str) -> Option<Vec<Line<'_>>> {
    let mut all = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    (all.next()? == "#EXTM3U").then(|| {
        all.filter(|l| !l.is_empty())
            .filter_map(|l| match l.strip_prefix("#EXT") {
                Some(tag) => {
                    let (name, value) = tag.split_once(':').unwrap_or((tag, ""));
                    Some(Line::Tag(name, value))
                }
                None => (!l.starts_with('#')).then_some(Line::Uri(l)),
            })
            .collect()
    })
}

/// An attribute list (`KEY=value,KEY="quoted, value"`) as pairs, quotes removed.
fn attrs(list: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = list;
    while let Some((key, after)) = rest.split_once('=') {
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').map_or((quoted, ""), |(v, n)| (v, n)),
            None => after.split_once(',').unwrap_or((after, "")),
        };
        out.push((key.trim(), value));
        rest = next.trim_start_matches(',');
    }
    out
}

fn attr<'a>(list: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    list.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Parses an HLS playlist fetched from `base`.
pub fn parse(text: &str, base: &str, resolve: Resolve) -> Result<Parsed, Refusal> {
    let lines = lines(text).ok_or_else(|| Refusal::Failed("not an HLS playlist".into()))?;
    if lines
        .iter()
        .any(|l| matches!(l, Line::Tag("-X-STREAM-INF", _)))
    {
        master(&lines, base, resolve).map(Parsed::Master)
    } else {
        media(&lines, base, resolve).map(Parsed::Media)
    }
}

/// A media playlist's plan; a master playlist here is an error.
pub fn parse_media(text: &str, base: &str, resolve: Resolve) -> Result<Plan, Refusal> {
    match parse(text, base, resolve)? {
        Parsed::Media(plan) => Ok(plan),
        Parsed::Master(_) => Err(Refusal::Failed("expected a media playlist".into())),
    }
}

/// The variants a detected playlist offers: a master's streams, or a media playlist as one.
pub fn variants(text: &str, base: &str, resolve: Resolve) -> Result<Vec<Variant>, Refusal> {
    match parse(text, base, resolve)? {
        Parsed::Master(v) => Ok(v),
        Parsed::Media(plan) => Ok(vec![Variant {
            // A playlist of WebVTT segments is subtitles.
            track: if plan.container.is_subtitle() {
                Track::Subtitle
            } else {
                Track::Muxed
            },
            container: plan.container,
            height: None,
            bandwidth: None,
            codecs: String::new(),
            size: None,
            source: Source::Planned(plan),
            group: None,
            headers: vec![],
            lang: None,
        }]),
    }
}

/// A key a DRM system has to open, or a method other than plain AES-128 (`attrs` of an
/// `EXT-X-KEY` or `EXT-X-SESSION-KEY`).
fn is_drm(key: &[(&str, &str)]) -> bool {
    let format_drm = attr(key, "KEYFORMAT").is_some_and(|f| !f.eq_ignore_ascii_case("identity"));
    match attr(key, "METHOD") {
        Some("NONE") => false,
        Some("AES-128") => format_drm,
        _ => true,
    }
}

fn master(lines: &[Line], base: &str, resolve: Resolve) -> Result<Vec<Variant>, Refusal> {
    let tags = |name: &'static str| {
        lines.iter().filter_map(move |l| match l {
            Line::Tag(n, v) if *n == name => Some(attrs(v)),
            _ => None,
        })
    };
    if tags("-X-SESSION-KEY").any(|k| is_drm(&k)) {
        return Err(Refusal::Protected);
    }
    // Audio and subtitle renditions in their own playlists, as `(track, container)` by TYPE.
    const RENDITIONS: [(&str, Track, Option<Container>); 2] = [
        ("AUDIO", Track::Audio, None),
        ("SUBTITLES", Track::Subtitle, Some(Container::Vtt)),
    ];
    let rendition = |(kind, track, fixed): (&str, Track, Option<Container>)| {
        tags("-X-MEDIA")
            .filter(move |a| attr(a, "TYPE") == Some(kind))
            .filter_map(move |a| {
                let uri = attr(&a, "URI")?;
                Some(Variant {
                    track,
                    container: fixed
                        .or_else(|| Container::of_url(uri))
                        .unwrap_or(Container::Ts),
                    height: None,
                    bandwidth: None,
                    codecs: attr(&a, "NAME").unwrap_or_default().to_owned(),
                    size: None,
                    source: Source::HlsPlaylist(join(resolve, base, uri)),
                    group: attr(&a, "GROUP-ID").map(str::to_owned),
                    headers: vec![],
                    lang: attr(&a, "LANGUAGE").map(str::to_owned),
                })
            })
            .collect::<Vec<_>>()
    };
    let [audio, subtitles] = RENDITIONS.map(rendition);
    let mut out = Vec::new();
    let mut pending: Option<Vec<(&str, &str)>> = None;
    for line in lines {
        match line {
            Line::Tag("-X-STREAM-INF", v) => pending = Some(attrs(v)),
            Line::Uri(uri) => {
                if let Some(a) = pending.take() {
                    out.push(stream(&a, uri, &audio, base, resolve));
                }
            }
            _ => {}
        }
    }
    out.extend(audio);
    if out.is_empty() {
        return Err(Refusal::Failed("the playlist lists no streams".into()));
    }
    out.extend(subtitles);
    Ok(out)
}

/// One `EXT-X-STREAM-INF` (its attributes) and the playlist URI after it.
fn stream(
    a: &[(&str, &str)],
    uri: &str,
    audio: &[Variant],
    base: &str,
    resolve: Resolve,
) -> Variant {
    let group = attr(a, "AUDIO");
    let separate = group.is_some_and(|g| audio.iter().any(|r| r.group.as_deref() == Some(g)));
    let resolution = attr(a, "RESOLUTION");
    let codecs = attr(a, "CODECS");
    // A variant whose codecs name no picture and which has no resolution is sound only
    // (Apple's `gear0`), not "the smallest video".
    let sound_only =
        resolution.is_none() && codecs.is_some_and(|c| !c.trim().is_empty() && !names_picture(c));
    let number = |key| attr(a, key).and_then(|v| v.parse::<u64>().ok());
    Variant {
        track: if sound_only {
            Track::Audio
        } else if separate {
            Track::Video
        } else {
            Track::Muxed
        },
        container: Container::of_url(uri).unwrap_or(Container::Ts),
        height: resolution.and_then(|r| r.split_once('x')?.1.parse().ok()),
        bandwidth: number("AVERAGE-BANDWIDTH").or(number("BANDWIDTH")),
        codecs: codecs.unwrap_or_default().to_owned(),
        size: None,
        source: Source::HlsPlaylist(join(resolve, base, uri)),
        group: group.filter(|_| separate && !sound_only).map(str::to_owned),
        headers: vec![],
        lang: None,
    }
}

/// Whether a `CODECS` list names a video codec (RFC 6381 four-character codes).
fn names_picture(codecs: &str) -> bool {
    const VIDEO: [&str; 9] = [
        "avc1", "avc3", "hvc1", "hev1", "dvh1", "dvhe", "av01", "vp09", "vp8",
    ];
    codecs.split(',').any(|c| {
        let c = c.trim().to_ascii_lowercase();
        VIDEO.iter().any(|p| c.starts_with(p)) || c.starts_with("vp9")
    })
}

/// The variants of a master, now that one of its media playlists has shown what the segments
/// are (a master names no container: MPEG-TS or fragmented MP4 is only seen in a playlist,
/// by its `EXT-X-MAP`): the same for every variant of a stream.
pub fn with_container(mut variants: Vec<Variant>, plan: Container) -> Vec<Variant> {
    for v in &mut variants {
        if matches!(v.source, Source::HlsPlaylist(_)) && v.track != Track::Subtitle {
            v.container = match (v.track, plan) {
                (Track::Audio, Container::Mp4) => Container::M4a,
                _ => plan,
            };
        }
    }
    variants
}

/// `0x` followed by 32 hex digits.
fn parse_iv(text: &str) -> Option<[u8; 16]> {
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))?;
    if hex.len() != 32 {
        return None;
    }
    let mut iv = [0u8; 16];
    for (i, byte) in iv.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(iv)
}

/// The IV of segment number `sequence` when the key gives none.
fn sequence_iv(sequence: u64) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[8..].copy_from_slice(&sequence.to_be_bytes());
    iv
}

/// A `length[@offset]` byte range, the offset optional.
type Range = (u64, Option<u64>);

/// An `EXT-X-MAP`'s URI and range.
type MapRef<'a> = (&'a str, Option<Range>);

/// `length[@offset]` as a range with its optional offset.
fn byte_range(text: &str) -> Option<Range> {
    let (len, offset) = match text.split_once('@') {
        Some((len, offset)) => (len, Some(offset.trim().parse().ok()?)),
        None => (text, None),
    };
    Some((len.trim().parse().ok()?, offset))
}

fn media(lines: &[Line], base: &str, resolve: Resolve) -> Result<Plan, Refusal> {
    let mut sequence = 0u64;
    let mut ended = false;
    let mut key: Option<Vec<(&str, &str)>> = None;
    let mut map: Option<MapRef<'_>> = None;
    let mut map_sent: Option<MapRef> = None;
    let mut range: Option<Range> = None;
    let mut last_end: Option<(String, u64)> = None;
    let mut segments = Vec::new();
    let mut count = 0u64;
    let mut first_uri = None;
    for line in lines {
        match line {
            Line::Tag("-X-MEDIA-SEQUENCE", v) => sequence = v.trim().parse().unwrap_or(0),
            Line::Tag("-X-ENDLIST", _) => ended = true,
            Line::Tag("-X-KEY", v) => {
                key = Some(attrs(v)).filter(|a| attr(a, "METHOD") != Some("NONE"))
            }
            Line::Tag("-X-MAP", v) => {
                let a = attrs(v);
                map = attr(&a, "URI").map(|uri| (uri, attr(&a, "BYTERANGE").and_then(byte_range)));
            }
            Line::Tag("-X-BYTERANGE", v) => range = byte_range(v),
            Line::Uri(uri) => {
                if key.as_deref().is_some_and(is_drm) {
                    return Err(Refusal::Protected);
                }
                if map != map_sent
                    && let Some((uri, r)) = map
                {
                    segments.push(Segment {
                        url: join(resolve, base, uri),
                        range: r.map(|(len, off)| ByteRange {
                            start: off.unwrap_or(0),
                            len,
                        }),
                        key: None,
                    });
                }
                map_sent = map;
                let url = join(resolve, base, uri);
                let range = range.take().map(|(len, offset)| {
                    let follows = last_end
                        .as_ref()
                        .filter(|(u, _)| *u == url)
                        .map(|(_, e)| *e);
                    ByteRange {
                        start: offset.or(follows).unwrap_or(0),
                        len,
                    }
                });
                last_end = range.map(|r| (url.clone(), r.start.saturating_add(r.len)));
                let aes = match &key {
                    Some(k) => {
                        let uri = attr(k, "URI").ok_or_else(|| {
                            Refusal::Failed("an AES-128 key without a URI".into())
                        })?;
                        let iv = match attr(k, "IV") {
                            Some(text) => parse_iv(text).ok_or_else(|| {
                                Refusal::Failed("an AES-128 key with a bad IV".into())
                            })?,
                            None => sequence_iv(sequence.saturating_add(count)),
                        };
                        Some(AesKey {
                            uri: join(resolve, base, uri),
                            iv,
                        })
                    }
                    None => None,
                };
                first_uri.get_or_insert(*uri);
                count += 1;
                segments.push(Segment {
                    url,
                    range,
                    key: aes,
                });
            }
            _ => {}
        }
    }
    if !ended {
        return Err(Refusal::Live);
    }
    if count == 0 {
        return Err(Refusal::Failed("the playlist has no segments".into()));
    }
    let container = if map.is_some() {
        Container::Mp4
    } else {
        match first_uri.and_then(Container::of_url) {
            Some(Container::Mp4 | Container::M4a) | None => Container::Ts,
            Some(other) => other,
        }
    };
    Ok(Plan {
        segments,
        container,
        periods: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::test_resolve;

    fn parse(text: &str, base: &str) -> Result<Parsed, Refusal> {
        super::parse(text, base, &test_resolve)
    }
    fn parse_media(text: &str, base: &str) -> Result<Plan, Refusal> {
        super::parse_media(text, base, &test_resolve)
    }
    fn variants(text: &str, base: &str) -> Result<Vec<Variant>, Refusal> {
        super::variants(text, base, &test_resolve)
    }

    const BASE: &str = "https://cdn.test/hls/master.m3u8";

    const MASTER: &str = "#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"English\",DEFAULT=YES,URI=\"audio/en.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"aud\"
v1080/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1200000,AVERAGE-BANDWIDTH=1000000,RESOLUTION=854x480
v480/index.m3u8
#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=90000,URI=\"iframes.m3u8\"
";

    #[test]
    fn sound_only_variants_are_audio_and_a_playlist_names_the_container() {
        let text = "#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=2000000,CODECS=\"mp4a.40.2, avc1.4d401f\"
gear4/prog_index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=41457,CODECS=\"mp4a.40.2\"
gear0/prog_index.m3u8
";
        let Parsed::Master(v) = parse(text, BASE).unwrap() else {
            panic!("not a master")
        };
        assert_eq!((v[0].track, v[1].track), (Track::Muxed, Track::Audio));
        let fmp4 = with_container(v, Container::Mp4);
        assert_eq!(
            (fmp4[0].container, fmp4[1].container),
            (Container::Mp4, Container::M4a)
        );
        assert!(names_picture("mp4a.40.2, hvc1.2.4.L93") && !names_picture("mp4a.40.5,ec-3"));
    }

    #[test]
    fn a_master_lists_its_streams_and_audio() {
        let Parsed::Master(v) = parse(MASTER, BASE).unwrap() else {
            panic!("not a master")
        };
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].track, Track::Video);
        assert_eq!(v[0].height, Some(1080));
        assert_eq!(v[0].group.as_deref(), Some("aud"));
        assert_eq!(
            v[0].source,
            Source::HlsPlaylist("https://cdn.test/hls/v1080/index.m3u8".into())
        );
        assert_eq!(
            (v[1].track, v[1].bandwidth, v[1].height),
            (Track::Muxed, Some(1_000_000), Some(480))
        );
        assert_eq!(v[2].track, Track::Audio);
        assert_eq!(
            v[2].source,
            Source::HlsPlaylist("https://cdn.test/hls/audio/en.m3u8".into())
        );
    }

    #[test]
    fn a_media_playlist_carries_map_ranges_and_keys() {
        let text = "#EXTM3U
#EXT-X-TARGETDURATION:4
#EXT-X-MEDIA-SEQUENCE:7
#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"700@0\"
#EXT-X-KEY:METHOD=AES-128,URI=\"/keys/k1\"
#EXTINF:4,
#EXT-X-BYTERANGE:1000@700
media.mp4
#EXTINF:4,
#EXT-X-BYTERANGE:500
media.mp4
#EXT-X-KEY:METHOD=AES-128,URI=\"k2\",IV=0x000102030405060708090A0B0C0D0E0F
#EXTINF:4,
#EXT-X-BYTERANGE:300
media.mp4
#EXT-X-KEY:METHOD=NONE
#EXTINF:4,
other.mp4
#EXT-X-ENDLIST
";
        let plan = parse_media(text, "https://cdn.test/v/index.m3u8").unwrap();
        assert_eq!(plan.container, Container::Mp4);
        let s = &plan.segments;
        assert_eq!(s.len(), 5);
        assert_eq!(s[0].url, "https://cdn.test/v/init.mp4");
        assert_eq!(s[0].range, Some(ByteRange { start: 0, len: 700 }));
        assert_eq!(
            s[1].range,
            Some(ByteRange {
                start: 700,
                len: 1000
            })
        );
        assert_eq!(
            s[2].range,
            Some(ByteRange {
                start: 1700,
                len: 500
            })
        );
        assert_eq!(
            s[3].range,
            Some(ByteRange {
                start: 2200,
                len: 300
            })
        );
        let k1 = s[1].key.as_ref().unwrap();
        assert_eq!(k1.uri, "https://cdn.test/keys/k1");
        assert_eq!(k1.iv, sequence_iv(7));
        // The key holds for the next segment, with that segment's own number.
        assert_eq!(s[2].key.as_ref().unwrap().iv, sequence_iv(8));
        let k2 = s[3].key.as_ref().unwrap();
        assert_eq!(k2.uri, "https://cdn.test/v/k2");
        assert_eq!(k2.iv, core::array::from_fn(|i| i as u8));
        assert_eq!((s[4].key.as_ref(), s[4].range), (None, None));
    }

    #[test]
    fn subtitle_renditions_are_listed_with_their_language() {
        let text = "#EXTM3U
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"English\",LANGUAGE=\"en\",DEFAULT=YES,URI=\"subs/en.m3u8\"
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"Deutsch\",LANGUAGE=\"de\",URI=\"subs/de.m3u8\"
#EXT-X-MEDIA:TYPE=CLOSED-CAPTIONS,GROUP-ID=\"cc\",NAME=\"CC1\",INSTREAM-ID=\"CC1\"
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,SUBTITLES=\"subs\",CLOSED-CAPTIONS=\"cc\"
v360/index.m3u8
";
        let Parsed::Master(v) = parse(text, BASE).unwrap() else {
            panic!("not a master")
        };
        let subs: Vec<(&str, Option<&str>, &Source)> = v
            .iter()
            .filter(|v| v.track == Track::Subtitle)
            .map(|v| (v.codecs.as_str(), v.lang.as_deref(), &v.source))
            .collect();
        assert_eq!(
            subs,
            [
                (
                    "English",
                    Some("en"),
                    &Source::HlsPlaylist("https://cdn.test/hls/subs/en.m3u8".into())
                ),
                (
                    "Deutsch",
                    Some("de"),
                    &Source::HlsPlaylist("https://cdn.test/hls/subs/de.m3u8".into())
                ),
            ]
        );
        // The segments' container is the video's, never the subtitles'.
        let fmp4 = with_container(v, Container::Mp4);
        assert!(
            fmp4.iter()
                .all(|v| (v.track == Track::Subtitle) == (v.container == Container::Vtt))
        );
        // A playlist of WebVTT segments read alone is subtitles.
        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nseg0.vtt\n#EXTINF:6,\nseg1.webvtt\n#EXT-X-ENDLIST\n";
        let v = variants(media, BASE).unwrap();
        assert_eq!(
            (v[0].track, v[0].container),
            (Track::Subtitle, Container::Vtt)
        );
    }

    #[test]
    fn ts_segments_join_as_ts() {
        let text = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n#EXTINF:2,\nb.ts\n#EXT-X-ENDLIST\n";
        let plan = parse_media(text, BASE).unwrap();
        assert_eq!(plan.container, Container::Ts);
        assert_eq!(plan.segments[1].url, "https://cdn.test/hls/b.ts");
        let v = variants(text, BASE).unwrap();
        assert_eq!((v.len(), v[0].track), (1, Track::Muxed));
        assert!(matches!(v[0].source, Source::Planned(_)));
    }

    #[test]
    fn drm_keys_are_protected() {
        let with = |key: &str| {
            format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n{key}\n#EXTINF:2,\na.ts\n#EXT-X-ENDLIST\n")
        };
        for key in [
            "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://k\",KEYFORMAT=\"com.apple.streamingkeydelivery\"",
            "#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:x\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"",
            "#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"urn:uuid:9a04f079-9840-4286-ab92-e65be0885f95\"",
            "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"k\"",
        ] {
            assert_eq!(parse(&with(key), BASE), Err(Refusal::Protected), "{key}");
        }
        let plain = with("#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"identity\"");
        assert!(parse_media(&plain, BASE).unwrap().segments[0].key.is_some());
        let session = "#EXTM3U\n#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n";
        assert_eq!(parse(session, BASE), Err(Refusal::Protected));
    }

    #[test]
    fn live_and_junk_are_refused() {
        let live = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n";
        assert_eq!(parse(live, BASE), Err(Refusal::Live));
        assert!(matches!(parse("<html>", BASE), Err(Refusal::Failed(_))));
        let bad_iv = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",IV=0x12\n#EXTINF:2,\na.ts\n#EXT-X-ENDLIST\n";
        assert!(matches!(parse(bad_iv, BASE), Err(Refusal::Failed(_))));
    }

    #[test]
    fn huge_byterange_and_media_sequence_do_not_overflow() {
        let m3u8 = "#EXTM3U\n\
            #EXT-X-TARGETDURATION:2\n\
            #EXT-X-MEDIA-SEQUENCE:18446744073709551615\n\
            #EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n\
            #EXT-X-BYTERANGE:18446744073709551615@10\n\
            #EXTINF:2,\n\
            a.ts\n\
            #EXTINF:2,\n\
            b.ts\n\
            #EXT-X-ENDLIST\n";
        let plan = parse_media(m3u8, BASE).unwrap();
        assert_eq!(plan.segments.len(), 2);
        assert_eq!(
            plan.segments[1].key.as_ref().unwrap().iv,
            sequence_iv(u64::MAX)
        );
    }
}
