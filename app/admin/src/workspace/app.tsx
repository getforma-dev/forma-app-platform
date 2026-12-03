import { h, mount, createShow, createList } from '@getforma/core';

// The protected workspace entry: rendered only for a live workspace session.
// APP-076 G9: it lists the saved works the member may open now, each a plain
// link to its work page and, when the member may write its records, to the
// record page of a fresh record. The Rust handler resolves every item under
// the session's fenced, scoped transaction; this page only lays them out. An
// empty listing says only that there is nothing to open yet. APP-026: the
// company home leads with recent work and Library suggestions.
type RecordLink = { id: string; label: string; href: string };
type Item = { id: string; title: string; href: string; canvas: string; hasRecords: boolean; records: RecordLink[] };
type WorkspaceProps = {
  csrfSignout: string;
  csrfSignoutAll: string;
  hasItems: boolean;
  items: Item[];
  // APP-026: the company home's short lists, cut by the Rust handler from the
  // same authorized listing (recent work first, then Library suggestions).
  hasRecent: boolean;
  recent: Item[];
  hasSuggested: boolean;
  suggested: Item[];
};

function Workspace(props: WorkspaceProps) {
  return (
    <main class="page">
      <a class="forma-brand" href="/" aria-label="Forma home"><span class="forma-mark-tile" aria-hidden="true"><span class="forma-mark"></span></span><span>forma<span class="forma-dot">.</span></span><span class="forma-product">canvas</span></a>
      <h1>Workspace</h1>
      <p class="lede">You are signed in.</p>
      <a class="canvas-entry" href="/canvas">Open the canvas</a>
      {createShow(() => props.hasRecent, () => (
        <section class="home-list" aria-labelledby="home-recent">
          <h2 id="home-recent">Recent work</h2>
          <ul class="openable home-recent">
            {createList(() => props.recent, item => item.id, item => (
              <li>
                <a href={item.href}>{item.title}</a>
                <a class="canvas-link" href={item.canvas}>Open on canvas</a>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {createShow(() => props.hasSuggested, () => (
        <section class="home-list" aria-labelledby="home-suggested">
          <h2 id="home-suggested">Suggested for you</h2>
          <p class="help">Ready-made apps from the Library that you can use.</p>
          <ul class="openable home-suggested">
            {createList(() => props.suggested, item => item.id, item => (
              <li>
                <a href={item.href}>{item.title}</a>
                <a class="canvas-link" href={item.canvas}>Open on canvas</a>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <h2>Saved work</h2>
      {props.hasItems ? null : <p>Nothing to open yet.</p>}
      {createShow(() => props.hasItems, () => (
        <ul class="openable">
          {createList(() => props.items, item => item.id, item => (
            <li>
              <a href={item.href}>{item.title}</a>
              <a class="canvas-link" href={item.canvas}>Open on canvas</a>
              <p class="label">Saved work.</p>
              {createShow(() => item.hasRecords, () => (
                <ul>
                  {createList(() => item.records, record => record.id, record => (
                    <li>
                      <a href={record.href}>{record.label}</a>
                    </li>
                  ))}
                </ul>
              ))}
            </li>
          ))}
        </ul>
      ))}
      <form method="post" action="/auth/signout">
        <input type="hidden" name="csrf" value={props.csrfSignout} />
        <button type="submit">Sign out</button>
      </form>
      <form method="post" action="/auth/signout-all">
        <input type="hidden" name="csrf" value={props.csrfSignoutAll} />
        <button type="submit">Sign out everywhere</button>
      </form>
    </main>
  );
}

mount(() => Workspace({ csrfSignout: '', csrfSignoutAll: '', hasItems: false, items: [], hasRecent: false, recent: [], hasSuggested: false, suggested: [] }), '#app');
