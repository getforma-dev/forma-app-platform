// APP-150: the toolbar's Favorites menu (☆). It lists this member's favorite
// sections (`section-favorites.ts`), goes to one, removes a mark, and marks
// the current view of the canvas or the selected app (the part last clicked
// on its open page, else the whole page). View layout only: nothing here
// fetches, creates an app or changes a record.
import { canvasApi, stackBoard as board } from './board';
import { selectedCanvasItem } from './controls';
import { el, announce } from './render';
import { appViewForWork, appViewOf, setAppView } from './unite';
import {
  addSection, goToSection, loadSections, newSectionId, nextViewName, removeSection, saveSections, sameSection,
  type FavoriteSection, type PartSection, type SectionNavigator,
} from './section-favorites';

let documentRef: Document | null = null;
let member = '';
let sections: FavoriteSection[] = [];
/** The app part the member last pressed on an app page (what "the selected part" means). */
let lastPart: HTMLElement | null = null;

const KIND_LABEL = (section: FavoriteSection): string => section.kind === 'view' ? 'Canvas' : section.card ? 'App part' : 'App';

function render(): void {
  const list = documentRef?.getElementById('cv-favorites-list');
  if (!documentRef || !list) return;
  if (!sections.length) {
    list.replaceChildren(el(documentRef, 'p', { class: 'cv-favorites-empty' }, 'No favorites yet. Favorite a view of the canvas or a part of an app to come back to it.'));
    return;
  }
  list.replaceChildren(...sections.map((section) => el(documentRef!, 'div', { class: 'cv-favorites-row', role: 'none' },
    el(documentRef!, 'button', { type: 'button', role: 'menuitem', 'data-section-go': section.id, title: `Go to ${section.name}` },
      el(documentRef!, 'span', { class: 'cv-favorites-name' }, section.name),
      el(documentRef!, 'span', { class: 'cv-kbd-group' }, KIND_LABEL(section))),
    el(documentRef!, 'button', { type: 'button', role: 'menuitem', class: 'cv-favorites-remove', 'data-section-remove': section.id, 'aria-label': `Remove ${section.name} from favorites`, title: 'Remove from favorites' }, '×'))));
}

function store(next: FavoriteSection[]): void {
  sections = next;
  saveSections(member, sections);
  render();
}

function markView(): string {
  const camera = canvasApi()?.getCamera();
  if (!camera) return 'The canvas is still starting. Try again.';
  const spot = { kind: 'view' as const, panX: camera.panX, panY: camera.panY, zoom: camera.zoom };
  const known = sameSection(sections, spot);
  if (known) return `This view is already in your favorites as ${known.name}.`;
  const name = nextViewName(sections);
  const { sections: next, added } = addSection(sections, { id: newSectionId(), name, ...spot });
  if (!added) return 'This view could not be added to your favorites.';
  store(next);
  return `${name} is in your favorites.`;
}

/** The selected app's mark: the part last pressed on its page, else the whole page. */
function partOfSelection(): Omit<PartSection, 'id'> | null {
  const item = selectedCanvasItem() ?? canvasApi()?.activeItem() ?? null;
  const view = appViewOf(item);
  if (!item || !view) return null;
  const title = board.group(view.work)?.title ?? 'App';
  const pressed = lastPart && lastPart.isConnected && item.contains(lastPart) && !lastPart.closest('[hidden]') ? lastPart : null;
  const card = pressed?.dataset.card ?? '';
  if (!card || pressed?.dataset.kind === 'app' || !view.cards.includes(card)) return { kind: 'part', name: title, app: view.app, work: view.work, card: '' };
  const label = (pressed?.getAttribute('aria-label') ?? '').trim();
  return { kind: 'part', name: label && label !== title ? `${title} · ${label}` : title, app: view.app, work: view.work, card };
}

function markPart(): string {
  const part = partOfSelection();
  if (!part) return 'Select an app first. To favorite one part of it, open the app and click that part, then choose this again.';
  const known = sameSection(sections, part);
  if (known) return `${known.name} is already in your favorites.`;
  const { sections: next, added } = addSection(sections, { id: newSectionId(), ...part });
  if (!added) return 'That part could not be added to your favorites.';
  store(next);
  return `${part.name} is in your favorites.`;
}

function revealPart(item: HTMLElement, card: string): boolean {
  const part = Array.from(item.querySelectorAll<HTMLElement>('.cv-card[data-card]')).find((node) => node.dataset.card === card);
  const page = item.querySelector<HTMLElement>('[data-app-view-open]');
  if (!part || !page || part.closest('[hidden]')) return false;
  const scroll = () => {
    // The camera scales the page; scroll in the page's own pixels.
    const zoom = canvasApi()?.getCamera().zoom || 1;
    page.scrollTop += (part.getBoundingClientRect().top - page.getBoundingClientRect().top) / zoom - 12;
    board.flash(part.closest<HTMLElement>('.cv-unite-part') ?? part);
  };
  if (typeof requestAnimationFrame === 'function') requestAnimationFrame(scroll);
  else scroll();
  return true;
}

export const canvasNavigator: SectionNavigator = {
  restoreCamera: (camera) => canvasApi()?.restoreCamera(camera),
  pageOf: (app, work) => {
    const view = appViewForWork(work);
    return view && view.app === app ? { item: view.item, mode: view.mode } : null;
  },
  openPage: (app, work) => setAppView(app, work, 'open', { focus: false }),
  centerItem: (item) => canvasApi()?.centerItem(item),
  revealPart,
  flash: (item) => board.flash(item),
};

function closeMenu(): void {
  const menu = documentRef?.getElementById('cv-favorites-menu');
  if (menu && !menu.hidden) documentRef?.querySelector<HTMLElement>('[data-tool="favorites-menu"]')?.click();
}

/** Wires the Favorites menu once (after the board and the controls started). */
export function startSections(document_: Document): void {
  if (documentRef) return;
  const host = document_.getElementById('cv-canvas');
  if (!host || !document_.getElementById('cv-favorites-menu')) return;
  documentRef = document_;
  member = host.dataset.member ?? '';
  sections = loadSections(member);
  render();
  host.addEventListener('pointerdown', (event) => {
    const card = (event.target as Element | null)?.closest<HTMLElement>('.cv-item-unite .cv-card[data-card]');
    if (card) lastPart = card;
  }, true);
  document_.addEventListener('click', (event) => {
    const button = (event.target as Element | null)?.closest<HTMLElement>('[data-section-mark], [data-section-go], [data-section-remove]');
    if (!button || !button.closest('#cv-favorites-menu')) return;
    if (button.dataset.sectionMark) {
      announce(button.dataset.sectionMark === 'view' ? markView() : markPart(), document_);
      return;
    }
    const id = button.dataset.sectionGo ?? button.dataset.sectionRemove ?? '';
    const section = sections.find((row) => row.id === id);
    if (!section) return;
    if (button.dataset.sectionRemove !== undefined) {
      const index = sections.indexOf(section);
      store(removeSection(sections, id));
      const rows = document_.querySelectorAll<HTMLElement>('#cv-favorites-list [data-section-go]');
      (rows[Math.min(index, rows.length - 1)] ?? document_.querySelector<HTMLElement>('#cv-favorites-menu [data-section-mark]'))?.focus({ preventScroll: true });
      announce(`${section.name} is no longer a favorite. Nothing on the canvas changed.`, document_);
      return;
    }
    closeMenu();
    void goToSection(section, canvasNavigator).then((message) => announce(message, document_));
  });
}
