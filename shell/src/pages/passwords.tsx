// wubble 0.6.6's Passwords page (tag v0.6.6, pages.slint PasswordsPage; host pages.rs REVEAL_FOR), in the design's
// settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// Chrome's saved logins through chrome://wubble-passwords' handler (//wubble/pages_passwords.cc, Chrome's own
// password manager delegate). The status card is 0.6.6's vault card with Chrome's "Offer to save passwords" as its
// switch, Add, and a link to Chrome's page for checkup and the rest. A password shows on Show (a `revealed` event)
// for 30 s or until the tab is hidden; Copy is Chrome's (it never comes to the page); Edit changes the username or,
// when given, the password; Delete is held. Passkeys and federated sign-ins have no password to show.
import { useEffect, useRef, useState } from 'preact/hooks';
import { on, request } from '../bridge';
import { Toggle } from './touch-kit';
import { Button, Card, ConfirmButton, Empty, HoldButton, Lead, Note, PageFrame, Row, matches, run, usePage } from './list-kit';

interface Login { id: number; site: string; url: string; username: string; passkey: boolean; federated: boolean }
interface PasswordsState { loaded: boolean; logins: Login[]; saving: { on: boolean; managed: boolean } }
type Sheet = { id?: number; site: string; username: string; password: string } | null;

/** How long a shown password stays (0.6.6 REVEAL_FOR). */
const REVEAL_MS = 30_000;

/** Replies the host sends as events, by login: the page waits on them. */
const waiting = new Map<string, (payload: { ok?: boolean }) => void>();
const answer = (topic: string) => (payload: { id: number; ok?: boolean }) => {
  waiting.get(`${topic} ${payload.id}`)?.(payload);
  waiting.delete(`${topic} ${payload.id}`);
};
on('copied', answer('copied'));
on('edited', answer('edited'));
const reply = (topic: string, id: number, op: string, args: object) => new Promise<boolean>(resolve => {
  const key = `${topic} ${id}`;
  waiting.set(key, p => resolve(!!p.ok));
  // a host refusal rejects and emits no event (pages_passwords.cc): settle false instead of
  // leaving the waiter (and the caller's busy state) hanging forever
  request(op, args).then(undefined, () => { waiting.delete(key); resolve(false); });
});

export function PasswordsPage() {
  const st = usePage<PasswordsState>();
  const [q, setQ] = useState('');
  const [shown, setShown] = useState<{ id: number; password: string } | null>(null);
  const [sheet, setSheet] = useState<Sheet>(null);
  const [notice, setNotice] = useState('');
  const hide = useRef(0), saving = useRef(false);
  useEffect(() => {
    on<{ id: number; password: string | null }>('revealed', r => {
      clearTimeout(hide.current);
      setShown(r.password === null ? null : { id: r.id, password: r.password });
      hide.current = window.setTimeout(() => setShown(null), REVEAL_MS);
    });
    const away = () => { if (document.visibilityState === 'hidden') setShown(null); };
    document.addEventListener('visibilitychange', away);
    return () => { clearTimeout(hide.current); document.removeEventListener('visibilitychange', away); };
  }, []);
  const save = async () => {
    if (!sheet || saving.current) return;  // a second Save would overwrite the edit's waiter and orphan the first
    saving.current = true;
    try {
      // request, not run: run swallows refusals, which would read as saved
      const ok = sheet.id === undefined
        ? await request('passwords.add', sheet).then(() => true, () => false)
        : await reply('edited', sheet.id, 'passwords.edit', { id: sheet.id, username: sheet.username, password: sheet.password });
      setNotice(ok ? '' : sheet.id === undefined ? 'Not saved: check the site and the password, or it is saved already.' : 'Not changed.');
      if (ok) setSheet(null);
    } finally {
      saving.current = false;
    }
  };
  const field = (key: 'site' | 'username' | 'password', placeholder: string) => sheet && <input class="lp-field" value={sheet[key]} placeholder={placeholder}
    type={key === 'password' ? 'password' : 'text'} spellcheck={false} aria-label={placeholder} disabled={key === 'site' && sheet.id !== undefined}
    onInput={e => setSheet({ ...sheet, [key]: e.currentTarget.value })}
    onKeyDown={e => { if (e.key === 'Enter') save(); if (e.key === 'Escape') setSheet(null); }} />;
  const logins = (st?.logins ?? []).filter(l => matches(q, l.site, l.username)).sort((a, b) => a.site.localeCompare(b.site));
  return <PageFrame space={st?.space} title="Passwords" search="Search passwords" q={q} onQ={setQ}>
    <Card>
      <Row lead={<Lead icon="lock" />} title="Offer to save passwords"
        note={st?.saving.managed ? 'Your organization sets this.' : 'Wubble keeps them on this device, in Chrome’s password manager.'}>
        {st && !st.saving.managed && <Toggle size="sm" on={st.saving.on} label="Offer to save passwords" onChange={v => run('passwords.saving', { on: v })} />}
      </Row>
      <div class="lp-form">
        <Button label="Add" onClick={() => setSheet({ site: '', username: '', password: '' })} />
        <Button label="Checkup and more" href="chrome://password-manager/checkup" />
      </div>
      {notice && <Note text={notice} error />}
    </Card>
    {sheet && <Card>
      <div class="st-row"><span class="st-row-text"><span class="st-row-title">{sheet.id === undefined ? 'Add a password' : 'Edit password'}</span></span></div>
      <div class="lp-form">
        {field('site', 'Site, e.g. https://example.com')}
        {field('username', 'Username')}
        {field('password', sheet.id === undefined ? 'Password' : 'New password (empty keeps it)')}
        <Button label="Cancel" onClick={() => setSheet(null)} />
        <Button pri label="Save" onClick={save} />
      </div>
    </Card>}
    {st?.loaded && logins.length === 0 && <Empty text={q ? 'No passwords match' : 'No saved passwords'} />}
    {logins.length > 0 && <><div class="lp-gap" /><Card>{logins.map(l => {
      const secret = !l.passkey && !l.federated, open = shown?.id === l.id;
      return <Row key={l.id} lead={<Lead url={l.url} icon="lock" />} title={l.site} note={open ? shown.password : l.username || (l.passkey ? 'Passkey' : '')}>
        {secret && <Button label={open ? 'Hide' : 'Show'} onClick={() => open ? setShown(null) : run('passwords.reveal', { id: l.id })} />}
        {secret && <ConfirmButton idle="Copy" done="Copied" run={() => reply('copied', l.id, 'passwords.copy', { id: l.id })} />}
        {secret && <Button label="Edit" onClick={() => setSheet({ id: l.id, site: l.site, username: l.username, password: '' })} />}
        <HoldButton compact label="Delete" doneLabel="Deleted" onDone={() => run('passwords.delete', { id: l.id })} />
      </Row>;
    })}</Card></>}
  </PageFrame>;
}
