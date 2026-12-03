// APP-243 (an APP-104 leftover): the Library's "Shared with me" group.
//
// It lists the apps another account shared with this member by link and the
// member added to the canvas: the same verified inventory the connected cards
// are mounted from (`GET /v1/shared`, read by `shared/canvas-controller.ts`).
// A row is a reference, as the card is: the app stays view only, opens at its
// own `/s/{share}` address in a new tab, and is never copied, placed or
// removed from here.
//
// The controller decides what may be listed, by the rule the card itself
// follows: only the apps of an inventory verified within the card's display
// bound (`INVENTORY_LEASE_MS`, counted from the start of the request), and of
// those only the ones whose card is on the canvas and is not being removed,
// which is what a row's "On canvas" says. A failed read, an offline or hidden
// page, or a read that does not answer in time gives `null` here and the
// group lists nothing, so a name is never shown from an old answer.
//
// Not here yet: an app a teammate shared inside the organization. The canvas
// listing does not say who owns a work, so those still list under "My apps"
// (APP-243's open box).
import { isShareKey } from '../sharing/api';
import { el } from './render';

export type SharedEntry = { id: string; title: string };
export const SHARED_CATEGORY = 'shared';
export const SHARED_TITLE = 'Shared with me';

let inventory: readonly SharedEntry[] = [];
const signature = (entries: readonly SharedEntry[]) => JSON.stringify(entries.map((entry) => [entry.id, entry.title]));

/**
 * What the controller says may be listed now, or `null` when nothing is
 * verified (see above). Returns whether the list changed (the canvas polls;
 * an unchanged answer redraws nothing).
 */
export function setSharedInventory(entries: readonly SharedEntry[] | null): boolean {
  const next = (entries ?? []).filter((entry) => isShareKey(entry.id) && typeof entry.title === 'string').map(({ id, title }) => ({ id, title }));
  if (signature(next) === signature(inventory)) return false;
  inventory = next;
  return true;
}
export function sharedInventory(): readonly SharedEntry[] {
  return inventory;
}

function row(document_: Document, entry: SharedEntry): HTMLElement {
  return el(document_, 'li', { class: 'cv-lib-app cv-lib-shared has-on', 'data-shared': entry.id },
    el(document_, 'div', { class: 'cv-lib-app-head' },
      el(document_, 'div', { class: 'cv-lib-title-group' },
        el(document_, 'span', { class: 'cv-lib-dot', 'data-on': 'true', 'aria-hidden': 'true' }),
        el(document_, 'span', { class: 'cv-lib-app-title' }, ''),
        el(document_, 'span', { class: 'cv-lib-on' }, 'On canvas · View only')),
      el(document_, 'div', { class: 'cv-lib-view-actions' },
        el(document_, 'a', { class: 'cv-lib-all', href: `/s/${entry.id}`, target: '_blank', rel: 'noopener', title: 'Open this shared app in a new tab' }, 'Open'))));
}

/**
 * Draws the group's rows into `list` (the section's `.cv-lib-apps`): one per
 * entry, in the inventory's order. A row that is still listed is kept as it
 * is (only its title is refreshed), and nothing is moved when the order did
 * not change, so a focused "Open" keeps its focus across the canvas's polls.
 * A row that left the inventory is removed. Rows that are not this group's
 * are not touched.
 */
export function renderSharedWithMe(list: HTMLElement, entries: readonly SharedEntry[] = inventory): void {
  const document_ = list.ownerDocument;
  const kept = new Map<string, HTMLElement>();
  for (const node of Array.from(list.querySelectorAll<HTMLElement>('.cv-lib-shared'))) {
    const id = node.dataset.shared ?? '';
    if (entries.some((entry) => entry.id === id) && !kept.has(id)) kept.set(id, node);
    else node.remove();
  }
  const wanted: HTMLElement[] = [];
  for (const entry of entries) {
    if (!isShareKey(entry.id) || wanted.some((node) => node.dataset.shared === entry.id)) continue;
    const node = kept.get(entry.id) ?? row(document_, entry);
    const title = node.querySelector<HTMLElement>('.cv-lib-app-title');
    if (title && title.textContent !== entry.title) {
      title.textContent = entry.title;
      title.title = entry.title;
    }
    node.dataset.search = `${entry.title.toLowerCase()} shared with me`;
    wanted.push(node);
  }
  const current = Array.from(list.querySelectorAll<HTMLElement>('.cv-lib-shared'));
  if (current.length !== wanted.length || current.some((node, index) => node !== wanted[index])) list.append(...wanted);
}

/**
 * The group's section in the Library's Apps group: made when the first
 * shared app is listed, kept last (after "My apps"), counted as the other
 * categories are, and hidden while nothing is listed. Returns the section,
 * or null when there is none and nothing to list.
 */
export function syncSharedCategory(group: HTMLElement, entries: readonly SharedEntry[] = inventory): HTMLElement | null {
  const document_ = group.ownerDocument;
  let section = group.querySelector<HTMLElement>('.cv-lib-cat-shared');
  if (!section) {
    if (!entries.length) return null;
    section = el(document_, 'section', { class: 'cv-lib-cat cv-lib-cat-shared', 'data-category': SHARED_CATEGORY, 'aria-label': SHARED_TITLE },
      el(document_, 'h3', { class: 'cv-lib-cat-title' }, el(document_, 'span', {}, SHARED_TITLE), el(document_, 'span', { class: 'cv-lib-count' }, '')),
      el(document_, 'ul', { class: 'cv-lib-apps' }));
  }
  const list = section.querySelector<HTMLElement>('.cv-lib-apps');
  if (!list) return section;
  renderSharedWithMe(list, entries);
  if (section.parentElement !== group || section.nextElementSibling) group.append(section);
  const shown = list.querySelectorAll('.cv-lib-shared').length;
  const count = section.querySelector('.cv-lib-count');
  if (count) count.textContent = `${shown} ${shown === 1 ? 'app' : 'apps'}`;
  section.hidden = shown === 0;
  return section;
}
