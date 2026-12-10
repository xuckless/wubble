// wubble 0.6.6's Bookmarks page (tag v0.6.6, pages.slint BookmarksPage; core pages.rs flatten, filter_tree,
// folder_choices), in the design's settings style (list-kit.tsx). Part of wubble, GPL-3.0-only.
//
// Chrome's bookmarks through chrome://wubble-bookmarks' handler (//wubble/pages_bookmarks.cc): the tree under
// Chrome's own folders (open at first), a folder's chevron opening it; a search lists the matching links with their
// folder path. Rename, Move (to the end of a folder picked from the list) and New folder ask in place (0.6.6 asked
// in a sheet); Delete is the row's. Chrome's own folders, managed ones and everything while a policy stops editing
// keep still.
import { useEffect, useState } from 'preact/hooks';
import { Icon } from '../browser/icons';
import { Button, Card, Empty, Lead, PageFrame, Row, RowAction, matches, run, usePage } from './list-kit';

interface Node { id: number; title: string; url?: string; folder?: boolean; fixed?: boolean; managed?: boolean; children?: Node[] }
interface BookmarksState { loaded: boolean; editable: boolean; tree?: Node[] }
type Edit = { kind: 'rename' | 'move'; id: number } | { kind: 'folder' } | null;

/** Every node depth first, with its depth and folder path (0.6.6 flatten, filter_tree's path). */
function walk(nodes: Node[], open: (id: number) => boolean, depth = 0, path: string[] = []): { node: Node; depth: number; path: string }[] {
  return nodes.flatMap(node => [{ node, depth, path: path.join(' / ') },
    ...(node.folder && open(node.id) ? walk(node.children ?? [], open, depth + 1, [...path, node.title]) : [])]);
}

/** A name field that saves on Enter and gives up on Escape. */
function NameField({ value, onSave, onCancel }: { value: string; onSave(title: string): void; onCancel(): void }) {
  const [text, setText] = useState(value);
  return <div class="lp-form">
    <input class="lp-field" value={text} autoFocus spellcheck={false} aria-label="Name" onInput={e => setText(e.currentTarget.value)}
      onKeyDown={e => { if (e.key === 'Enter' && text.trim()) onSave(text.trim()); if (e.key === 'Escape') onCancel(); }} />
    <Button label="Cancel" onClick={onCancel} />
    <Button pri label="Save" disabled={!text.trim()} onClick={() => onSave(text.trim())} />
  </div>;
}

export function BookmarksPage() {
  const st = usePage<BookmarksState>();
  const [q, setQ] = useState('');
  const [shut, setShut] = useState<Set<number>>(new Set());
  const [opened, setOpened] = useState<Set<number>>(new Set());
  const [edit, setEdit] = useState<Edit>(null);
  const tree = st?.tree ?? [];
  // Chrome's own folders start open; the user's start shut.
  const top = new Set(tree.map(n => n.id));
  const isOpen = (id: number) => top.has(id) ? !shut.has(id) : opened.has(id);
  const toggle = (id: number) => (top.has(id) ? setShut : setOpened)(s => { const n = new Set(s); n.has(id) ? n.delete(id) : n.add(id); return n; });
  useEffect(() => setEdit(null), [q]);
  const all = walk(tree, () => true);
  const lines = q ? all.filter(l => l.node.url && matches(q, l.node.title, l.node.url)) : walk(tree, isOpen);
  const folders = all.filter(l => l.node.folder && !l.node.managed);
  const editable = !!st?.editable;
  return <PageFrame title="Bookmarks" search="Search bookmarks" q={q} onQ={setQ}
    toolbar={<>
      <Button label="Chrome’s bookmark manager" href="chrome://bookmarks/" />
      {editable && tree.length > 0 && <Button label="New folder" onClick={() => setEdit({ kind: 'folder' })} />}
    </>}>
    {edit?.kind === 'folder' && <Card>
      <div class="st-row"><span class="st-row-text"><span class="st-row-title">New folder in {tree[0].title}</span></span></div>
      <NameField value="" onCancel={() => setEdit(null)} onSave={title => { setEdit(null); run('bookmarks.folder', { in: tree[0].id, title }); }} />
    </Card>}
    {st?.loaded && lines.length === 0 && <Empty text={q ? 'No bookmarks match' : 'No bookmarks yet. Bookmark a page from the address bar to add one.'} />}
    {lines.length > 0 && <Card>{lines.map(({ node, depth, path }) => {
      const mine = editable && !node.fixed;
      return <div key={node.id}>
        <Row indent={q ? 0 : depth} lead={node.folder ? <Icon name={isOpen(node.id) ? 'folderOpen' : 'folder'} size={16} /> : <Lead url={node.url} />}
          title={node.title || node.url || ''} note={node.folder ? undefined : q ? path : node.url}
          href={node.folder ? undefined : node.url} onOpen={node.folder ? () => toggle(node.id) : undefined}>
          {mine && <Button label="Rename" onClick={() => setEdit({ kind: 'rename', id: node.id })} />}
          {mine && <Button label="Move" onClick={() => setEdit({ kind: 'move', id: node.id })} />}
          {mine && <RowAction icon="close" label="Delete" danger onClick={() => run('bookmarks.delete', { id: node.id })} />}
          {node.folder && <Icon name="chevron" size={16} class={`tp-chev ${isOpen(node.id) ? 'up' : ''}`} />}
        </Row>
        {edit && edit.kind === 'rename' && edit.id === node.id && <NameField value={node.title} onCancel={() => setEdit(null)}
          onSave={title => { setEdit(null); run('bookmarks.rename', { id: node.id, title }); }} />}
        {edit && edit.kind === 'move' && edit.id === node.id && <div class="lp-form">
          {/* a folder cannot go into itself or below itself */}
          {folders.filter(f => f.node.id !== node.id && !walk([node], () => true).some(l => l.node.id === f.node.id)).map(f =>
            <Button key={f.node.id} label={f.path ? `${f.path} / ${f.node.title}` : f.node.title}
              onClick={() => { setEdit(null); run('bookmarks.move', { id: node.id, to: f.node.id }); }} />)}
          <Button label="Cancel" onClick={() => setEdit(null)} />
        </div>}
      </div>;
    })}</Card>}
  </PageFrame>;
}
