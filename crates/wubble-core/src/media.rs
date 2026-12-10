//! The media downloader's pure half: which responses are media ([`detect`]), what a manifest
//! offers ([`hls`], [`dash`], [`youtube`]), which variant to take ([`select`]), the life of one
//! download ([`job`]), its file name ([`name`]) and a segmented WebVTT file put together
//! ([`subtitle`]). Subtitles are variants of their own ([`Track::Subtitle`]): sidecar files
//! (WebVTT, SRT, TTML) and HLS/DASH subtitle renditions, saved beside the video. The host fetches and writes (through Chromium's network
//! service); the store routes. Nothing here decrypts DRM: a stream that needs a DRM system (EME: Widevine,
//! PlayReady, FairPlay, ClearKey) is [`Refusal::Protected`] and never fetched. Plain HLS
//! AES-128 with a fetchable key is transport encryption: the host decrypts (BoringSSL) from the plan ([`AesKey`]).

pub mod dash;
pub mod detect;
pub mod downloader;
pub mod hls;
pub mod job;
pub mod name;
pub mod select;
pub mod subtitle;
pub mod youtube;

use serde::{Deserialize, Serialize};

/// The file format of a variant's bytes, which names the saved file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Container {
    Mp4,
    Webm,
    /// MPEG-TS (HLS segments joined as they are).
    Ts,
    M4a,
    Mp3,
    Ogg,
    /// WebVTT subtitles.
    Vtt,
    /// SubRip subtitles.
    Srt,
    /// TTML (DFXP) subtitles.
    Ttml,
    Other,
}

/// MIME type and file extension of each container, one table.
const CONTAINERS: &[(Container, &str, &[&str])] = &[
    (
        Container::Mp4,
        "mp4",
        &["video/mp4", "video/quicktime", "video/x-m4v"],
    ),
    (Container::Webm, "webm", &["video/webm", "audio/webm"]),
    (Container::Ts, "ts", &["video/mp2t"]),
    (
        Container::M4a,
        "m4a",
        &["audio/mp4", "audio/x-m4a", "audio/aac"],
    ),
    (Container::Mp3, "mp3", &["audio/mpeg", "audio/mp3"]),
    (
        Container::Ogg,
        "ogg",
        &["audio/ogg", "video/ogg", "audio/opus"],
    ),
    (Container::Vtt, "vtt", &["text/vtt"]),
    (
        Container::Srt,
        "srt",
        &["application/x-subrip", "text/srt", "application/srt"],
    ),
    (
        Container::Ttml,
        "ttml",
        &["application/ttml+xml", "application/ttaf+xml"],
    ),
];

impl Container {
    /// The saved file's extension.
    pub fn ext(self) -> &'static str {
        CONTAINERS
            .iter()
            .find(|(c, ..)| *c == self)
            .map_or("bin", |(_, ext, _)| ext)
    }

    /// The container of a MIME type (parameters ignored).
    pub fn of_mime(mime: &str) -> Option<Container> {
        let mime = mime.split(';').next()?.trim().to_ascii_lowercase();
        CONTAINERS
            .iter()
            .find(|(.., mimes)| mimes.contains(&mime.as_str()))
            .map(|(c, ..)| *c)
    }

    /// The container a URL's path extension names (`mov` and `m4v` are MP4, `webvtt` WebVTT,
    /// `dfxp` TTML).
    pub fn of_url(url: &str) -> Option<Container> {
        Some(match path_ext(url)?.as_str() {
            "mov" | "m4v" => Container::Mp4,
            "webvtt" => Container::Vtt,
            "dfxp" => Container::Ttml,
            ext => CONTAINERS.iter().find(|(_, e, _)| *e == ext)?.0,
        })
    }

    /// Subtitles, not sound or picture.
    pub fn is_subtitle(self) -> bool {
        matches!(self, Container::Vtt | Container::Srt | Container::Ttml)
    }
}

/// The lower-cased extension of a URL's path (no query, no fragment).
pub fn path_ext(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let path = path.split_once("://").map_or(path, |(_, rest)| rest);
    let last = path.rsplit('/').next()?;
    let (_, ext) = last.rsplit_once('.')?;
    (!ext.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// The host's URL resolver (`GURL::Resolve`): a reference against an absolute base, `None` when
/// it does not resolve. Every manifest parser takes one; nothing here parses a URL's grammar.
pub type Resolve<'a> = &'a dyn Fn(&str, &str) -> Option<String>;

/// `relative` resolved against `base`; `relative` itself when it does not resolve.
pub(crate) fn join(resolve: Resolve, base: &str, relative: &str) -> String {
    resolve(base, relative).unwrap_or_else(|| relative.to_owned())
}

/// The parts of an http(s) URL the detectors read: its lower-case host (no user info or port),
/// path and query (no `?`). Read by the one URL reader, [`crate::url::split_url`].
pub(crate) struct UrlParts<'a> {
    pub host: String,
    pub path: &'a str,
    pub query: &'a str,
}

pub(crate) fn url_parts(url: &str) -> Option<UrlParts<'_>> {
    let (scheme, authority, rest) = crate::url::split_url(url)?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = crate::url::without_port(authority);
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    (!host.is_empty()).then(|| UrlParts {
        host: host.to_ascii_lowercase(),
        path,
        query,
    })
}

/// `%XX` escapes decoded (invalid UTF-8 replaced); `+` stays a plus.
pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| {
            bytes
                .get(at..at + 2)
                .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())
        };
        match (bytes[i], hex(i + 1)) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A stand-in for the host's resolver in tests: absolute references, `/root` ones, and
/// directory-relative ones with `..` and `.` folded.
#[cfg(test)]
pub(crate) fn test_resolve(base: &str, reference: &str) -> Option<String> {
    if reference.contains("://") {
        return Some(reference.to_owned());
    }
    let (origin, path) = base
        .split_once("://")?
        .1
        .split_once('/')
        .map_or((base.split_once("://")?.1, ""), |(o, p)| (o, p));
    let scheme = base.split_once("://")?.0;
    let mut dirs: Vec<&str> = if reference.starts_with('/') {
        vec![]
    } else {
        let mut d: Vec<&str> = path.split('/').collect();
        d.pop();
        d
    };
    let (path_part, tail) = reference
        .find(['?', '#'])
        .map_or((reference, ""), |i| reference.split_at(i));
    for seg in path_part.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                dirs.pop();
            }
            s => dirs.push(s),
        }
    }
    let slash = if path_part.ends_with('/') { "/" } else { "" };
    Some(format!(
        "{scheme}://{origin}/{}{slash}{tail}",
        dirs.join("/")
    ))
}

/// What a variant carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Track {
    /// Video and sound in one stream.
    Muxed,
    Video,
    Audio,
    /// Subtitles: a file of their own, saved beside the video.
    Subtitle,
}

/// Part of a resource: `len` bytes from `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteRange {
    pub start: u64,
    pub len: u64,
}

impl ByteRange {
    /// The `Range` header's value.
    pub fn header(self) -> String {
        format!("bytes={}-{}", self.start, self.start + self.len.max(1) - 1)
    }
}

/// An HLS `METHOD=AES-128` key: fetched from `uri`, applied with `iv`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AesKey {
    pub uri: String,
    pub iv: [u8; 16],
}

/// One fetch of a download, in file order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub url: String,
    pub range: Option<ByteRange>,
    pub key: Option<AesKey>,
}

impl Segment {
    pub fn whole(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            range: None,
            key: None,
        }
    }
}

/// The segments of one track and what they join into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub segments: Vec<Segment>,
    pub container: Container,
    /// Where each later period of a multi-period DASH stream begins (an index into `segments`,
    /// at that period's own init segment): the joined file is cut there and concatenated, since
    /// one fragmented MP4 holds one init. Empty for one period.
    pub periods: Vec<usize>,
}

/// Bytes per ranged fetch of a single file (its segments).
pub const FILE_CHUNK: u64 = 8 << 20;

/// How a variant's bytes are fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// One file: fetched in [`FILE_CHUNK`] ranges when its size is known and the server takes
    /// ranges (so a download resumes and runs in parallel), else in one piece.
    File {
        url: String,
        size: Option<u64>,
        ranges: bool,
    },
    /// An HLS media playlist, fetched and expanded ([`hls::parse_media`]) when the download
    /// starts.
    HlsPlaylist(String),
    /// Segments known from the manifest itself.
    Planned(Plan),
}

impl Source {
    /// The plan of a source that needs no further fetch (`None` for an HLS playlist).
    pub fn plan(&self, container: Container) -> Option<Plan> {
        match self {
            Source::File { url, size, ranges } => Some(Plan {
                segments: file_segments(url, *size, *ranges),
                container,
                periods: vec![],
            }),
            Source::HlsPlaylist(_) => None,
            Source::Planned(plan) => Some(plan.clone()),
        }
    }
}

/// A single file's fetches: [`FILE_CHUNK`] ranges when it can be ranged, else the whole file.
pub fn file_segments(url: &str, size: Option<u64>, ranges: bool) -> Vec<Segment> {
    match size.filter(|&s| ranges && s > 0) {
        Some(size) => (0..size.div_ceil(FILE_CHUNK))
            .map(|i| {
                let start = i * FILE_CHUNK;
                Segment {
                    url: url.to_owned(),
                    range: Some(ByteRange {
                        start,
                        len: FILE_CHUNK.min(size - start),
                    }),
                    key: None,
                }
            })
            .collect(),
        None => vec![Segment::whole(url)],
    }
}

/// ISO BMFF box types only an encrypted (CENC/CBCS) stream carries: DRM system headers, the
/// track encryption box, encrypted sample entries (ISO/IEC 23001-7). The second guard after
/// the manifest's own markers: an MP4 stream's first bytes (its init segment) that hold one
/// are protected, and the download stops.
const ENCRYPTED_BOXES: [&[u8; 4]; 4] = [b"pssh", b"tenc", b"encv", b"enca"];

/// Whether the start of an MP4 stream names encryption.
pub fn looks_encrypted(init: &[u8]) -> bool {
    init.windows(4)
        .any(|w| ENCRYPTED_BOXES.iter().any(|b| w == *b))
}

/// One way to save a detected stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variant {
    pub track: Track,
    pub container: Container,
    /// Picture height in pixels, when the manifest says.
    pub height: Option<u32>,
    /// Bits per second, when the manifest says.
    pub bandwidth: Option<u64>,
    pub codecs: String,
    /// Bytes, when known.
    pub size: Option<u64>,
    pub source: Source,
    /// HLS: the audio group a video names, or an audio rendition's own group; pairs them.
    pub group: Option<String>,
    /// Headers every fetch of this variant sends (a site's client identity).
    pub headers: Vec<(String, String)>,
    /// Subtitles and sound: the language code the manifest gives (BCP 47, `en`, `pt-BR`).
    pub lang: Option<String>,
}

impl Variant {
    /// A single file as the response hook saw it.
    pub fn file(
        url: &str,
        track: Track,
        container: Container,
        size: Option<u64>,
        ranges: bool,
    ) -> Self {
        Self {
            track,
            container,
            height: None,
            bandwidth: None,
            codecs: String::new(),
            size,
            source: Source::File {
                url: url.to_owned(),
                size,
                ranges,
            },
            group: None,
            headers: vec![],
            lang: None,
        }
    }
}

/// Why a stream offers nothing to save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// Needs a DRM system: never fetched, never decrypted.
    Protected,
    /// A live stream (no end): recording is not supported.
    Live,
    /// A manifest shape this version does not take (DASH periods that do not line up, ...).
    Unsupported(String),
    /// The site's answer no longer has the shape the parser knows.
    SiteChanged(String),
    /// Fetching or parsing failed.
    Failed(String),
    /// A YouTube video, whose formats wubble asks YouTube for only when the user allowed it
    /// (`media.youtube`, off by default): nothing was asked.
    LookupOff,
}

impl Refusal {
    /// The menu's line for it.
    pub fn message(&self) -> String {
        match self {
            Refusal::Protected => "Protected, cannot be saved".into(),
            Refusal::Live => "Live stream, cannot be saved".into(),
            Refusal::Unsupported(what) => format!("Not supported: {what}"),
            Refusal::SiteChanged(what) => format!("This site changed: {what}"),
            Refusal::Failed(why) => format!("Cannot read the stream: {why}"),
            Refusal::LookupOff => "YouTube format lookup is off".into(),
        }
    }
}

/// What resolving a manifest gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub variants: Vec<Variant>,
    /// The stream's own title (a site's player data), over the page title.
    pub title: Option<String>,
    /// What the menu says of the stream besides its rows (a DASH manifest's ad periods left
    /// out).
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers_from_mime_and_url() {
        assert_eq!(
            Container::of_mime("Video/MP4; codecs=x"),
            Some(Container::Mp4)
        );
        assert_eq!(Container::of_mime("audio/mp4"), Some(Container::M4a));
        assert_eq!(Container::of_mime("text/html"), None);
        assert_eq!(
            Container::of_url("https://a.test/v/clip.MOV?x=1#t"),
            Some(Container::Mp4)
        );
        assert_eq!(
            Container::of_url("https://a.test/a.webm"),
            Some(Container::Webm)
        );
        assert_eq!(Container::of_url("https://a.test/dir.v/"), None);
        assert_eq!(Container::of_url("https://a.test"), None);
        assert_eq!(Container::Ts.ext(), "ts");
        assert_eq!(Container::Other.ext(), "bin");
        // Subtitles, by type and by extension.
        let subtitles = [
            (
                Container::of_mime("text/vtt; charset=utf-8"),
                Container::Vtt,
            ),
            (Container::of_mime("application/x-subrip"), Container::Srt),
            (Container::of_mime("application/ttml+xml"), Container::Ttml),
            (
                Container::of_url("https://a.test/s/en.webvtt?x"),
                Container::Vtt,
            ),
            (Container::of_url("https://a.test/s/en.VTT"), Container::Vtt),
            (Container::of_url("https://a.test/s/en.srt"), Container::Srt),
            (
                Container::of_url("https://a.test/s/en.dfxp"),
                Container::Ttml,
            ),
            (
                Container::of_url("https://a.test/s/en.ttml"),
                Container::Ttml,
            ),
        ];
        for (got, want) in subtitles {
            assert_eq!(got, Some(want));
            assert!(want.is_subtitle());
        }
        assert!(!Container::Mp4.is_subtitle() && !Container::Other.is_subtitle());
        assert_eq!(Container::Srt.ext(), "srt");
    }

    #[test]
    fn urls_join_through_the_hosts_resolver() {
        let join = |base, rel| join(&test_resolve, base, rel);
        assert_eq!(
            join("https://a.test/hls/master.m3u8", "v1/x.m3u8"),
            "https://a.test/hls/v1/x.m3u8"
        );
        assert_eq!(
            join("https://a.test/hls/m.m3u8", "/k.bin"),
            "https://a.test/k.bin"
        );
        assert_eq!(
            join("https://a.test/hls/m.m3u8", "../k.bin?x=1"),
            "https://a.test/k.bin?x=1"
        );
        assert_eq!(
            join("https://a.test/m", "https://b.test/s.ts"),
            "https://b.test/s.ts"
        );
        // A reference the resolver refuses stays as it is.
        assert_eq!(join("not a url", "s.ts"), "s.ts");
    }

    #[test]
    fn urls_split_into_host_path_and_query() {
        let cases = [
            (
                "https://User@WWW.You.test:8443/a/b?x=1#f",
                Some(("www.you.test", "/a/b", "x=1")),
            ),
            ("http://a.test", Some(("a.test", "", ""))),
            ("HTTPS://a.test/?q", Some(("a.test", "/", "q"))),
            ("ftp://a.test/x", None),
            ("data:video/mp4;base64,AA", None),
            ("https:///x", None),
        ];
        for (url, want) in cases {
            let got = url_parts(url).map(|p| (p.host, p.path.to_owned(), p.query.to_owned()));
            let want = want.map(|(h, p, q)| (h.to_owned(), p.to_owned(), q.to_owned()));
            assert_eq!(got, want, "{url}");
        }
        assert_eq!(
            percent_decode("Clip%20One%zz+x%E2%82%AC"),
            "Clip Onezz+x\u{20ac}".replace("zz", "%zz")
        );
    }

    #[test]
    fn encrypted_init_segments_are_seen() {
        let clear = [&b"\0\0\0\x18ftypiso6"[..], b"\0\0\0\x10moov\0\0\0\x08avc1"].concat();
        assert!(!looks_encrypted(&clear));
        let sealed = [&clear[..], b"\0\0\0\x20pssh\0\0"].concat();
        assert!(looks_encrypted(&sealed));
        assert!(looks_encrypted(b"....encv...."));
        assert!(!looks_encrypted(b""));
    }

    #[test]
    fn a_ranged_file_splits_into_chunks() {
        let segs = file_segments("u", Some(FILE_CHUNK * 2 + 5), true);
        assert_eq!(segs.len(), 3);
        assert_eq!(
            segs[2].range,
            Some(ByteRange {
                start: FILE_CHUNK * 2,
                len: 5
            })
        );
        assert_eq!(
            segs[0].range.unwrap().header(),
            format!("bytes=0-{}", FILE_CHUNK - 1)
        );
        assert_eq!(
            file_segments("u", Some(10), false),
            vec![Segment::whole("u")]
        );
        assert_eq!(file_segments("u", None, true), vec![Segment::whole("u")]);
        assert_eq!(file_segments("u", Some(0), true), vec![Segment::whole("u")]);
    }
}
