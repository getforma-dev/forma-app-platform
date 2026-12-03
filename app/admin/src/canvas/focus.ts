// APP-106 focus mode (Victor: "modals are awesome for focus work … a []
// button … brings their work into focus and they can switch too when in
// modal view. Then back to canvas for the whole picture").
//
// - Open: a card's focus button (`[ ]`, "Focus · F"), F with a card, stack or
//   frame selected, the frame's "Focus", the toolbar menu, or the deep link
//   `#focus=<card id>` (a refresh reopens the same card).
// - The card itself moves into a centered modal (about 80% of the viewport; a
//   full-screen sheet at phone width) over a dimmed, blurred canvas, and a
//   placeholder of the same size keeps its spot, so nothing on the canvas
//   re-flows. Nothing is rebuilt: form drafts, receipts, open details, scroll
//   and live updates carry on (the board runs every card that is not parked).
// - ← / → (or a swipe) walk the app's cards on the canvas, the stack the card
//   came from, or its unite frame; the thumbnail strip shows where you are,
//   jumps on click, and badges a records card with a record waiting for you.
// - Esc, the close button or a click on the backdrop return the card to its
//   spot and focus to the card. Focus is trapped in the modal (the rest of the
//   page is inert), and arrow keys never fire while typing.
// - APP-151: a middle click (a press, not a pan) on an app or one of its
//   components opens the same focus on that component; a widget has none.
//   Tab and Shift+Tab then move through the app: past the last control of
//   one component to the next component, before the first back to the
//   previous one, in the order ← / → walk. It is a view change only.
import { eventOriginatesInTextEntry } from '../canvas-vendor/index';
import { isOnBoard, onBoardSettled, paneKind, stackBoard as board } from './board';
import { el } from './render';
import { stackCardsOf } from './stacks';
import { appViewOf, frameCardsOf, isUniteItem, keepScroll, selectedAppCard } from './unite';
import { appComponentVisible } from '../presentation/presentation';
import { MIDDLE_CLICK_EVENT } from './middle-click';

type Session = {
  ids: string[];
  index: number;
  card: HTMLElement | null;
  placeholder: HTMLElement | null;
  opener: HTMLElement | null;
};

let documentRef: Document | null = null;
let dialog: HTMLElement | null = null;
let stage: HTMLElement | null = null;
let strip: HTMLElement | null = null;
let session: Session | null = null;
let observer: MutationObserver | null = null;
let lastPointed: HTMLElement | null = null;
const INERT = ['.cv-top', '#cv-canvas', '#cv-library', '.cv-dock'];
type FocusAsk = (card: HTMLElement | null, host: HTMLElement | null, focus: boolean) => void;
let focusAsk: FocusAsk | null = null;
export function setFocusAsk(callback: FocusAsk): void { focusAsk = callback; }

/**
 * APP-108: cards that are not an app's cards (a folder, an app's Summary, a
 * folder's Brief) can be focused too: each registers itself with its own
 * header for the focus button and an optional callback (a focused folder
 * becomes the bar's active folder). They are focused alone (no strip).
 */
type Standalone = { card: HTMLElement; label: string; onFocus?: () => void };
const standalone = new Map<string, Standalone>();
function svgFocus(document_: Document): SVGElement {
  const svg = document_.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '14');
  svg.setAttribute('height', '14');
  svg.setAttribute('aria-hidden', 'true');
  const path = document_.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', 'M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10');
  svg.append(path);
  return svg;
}
/** Registers a standalone card (it needs a `data-card` id); its focus button goes into `head`. */
export function registerFocusCard(card: HTMLElement, head: HTMLElement, label: string, onFocus?: () => void): void {
  const id = card.dataset.card ?? '';
  if (!/^[A-Za-z0-9_-]{1,96}$/.test(id)) return;
  standalone.set(id, { card, label, onFocus });
  // A deep link (`#focus=<id>`) or a reload may name this card before it existed
  // (it mounts after the board settles): open it once it is on the canvas.
  requestAnimationFrame(() => {
    if (!session && card.isConnected && location.hash === `#focus=${id}`) openFocus(id);
  });
  if (head.querySelector(':scope > [data-focus-card]')) return;
  const button = el(card.ownerDocument, 'button', { type: 'button', class: 'cv-card-focus', 'data-focus-card': '', 'aria-label': `Focus ${card.getAttribute('aria-label') ?? label}`, title: 'Focus · F' });
  button.append(svgFocus(card.ownerDocument));
  head.append(button);
}
/** The card left the canvas: it can no longer be focused (closed first if it is). */
export function unregisterFocusCard(card: HTMLElement): void {
  const id = card.dataset.card ?? '';
  if (session?.card === card) closeFocus();
  standalone.delete(id);
}
function cardOf(id: string): HTMLElement | undefined {
  return board.findCard(id)?.card ?? standalone.get(id)?.card;
}
function visiblePart(id: string): boolean {
  const found = board.findCard(id);
  return !found || appComponentVisible(found.group.app, found.group.work, found.card);
}
/** A dialog stacked above focus (a file viewer opened from a focused card) owns the keys. */
function modalAbove(): boolean {
  return Boolean(documentRef?.querySelector('[data-modal-above]'));
}
const FOCUSABLE = 'a[href], button:not([disabled]), input:not([type="hidden"]):not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

/**
 * Tab and Shift+Tab wrap inside `root` (a modal's focus trap; focus mode and
 * the shortcut sheet). Focus outside `root` comes back to its first control.
 */
export function trapTab(event: KeyboardEvent, root: HTMLElement): void {
  if (event.key !== 'Tab') return;
  const focusables = Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((node) => node.getClientRects().length > 0);
  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const active = root.ownerDocument.activeElement;
  if (!first || !last) return;
  if (!root.contains(active)) {
    event.preventDefault();
    first.focus();
  } else if (event.shiftKey && active === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && active === last) {
    event.preventDefault();
    first.focus();
  }
}

export function isFocusOpen(): boolean {
  return session !== null;
}
function focusedCard(): HTMLElement | null {
  return session?.card ?? null;
}

function svgIcon(document_: Document, d: string): SVGElement {
  const svg = document_.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '16');
  svg.setAttribute('height', '16');
  svg.setAttribute('aria-hidden', 'true');
  const path = document_.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', d);
  svg.append(path);
  return svg;
}

function build(document_: Document): HTMLElement {
  const prev = el(document_, 'button', { type: 'button', class: 'cv-focus-step', 'data-focus-step': '-1', 'aria-label': 'Previous card (←)', title: 'Previous (←)' });
  prev.append(svgIcon(document_, 'M10 3.5L5.5 8l4.5 4.5'));
  const next = el(document_, 'button', { type: 'button', class: 'cv-focus-step', 'data-focus-step': '1', 'aria-label': 'Next card (→)', title: 'Next (→)' });
  next.append(svgIcon(document_, 'M6 3.5L10.5 8 6 12.5'));
  const close = el(document_, 'button', { type: 'button', class: 'cv-focus-close', 'data-focus-close': '', 'aria-label': 'Back to the canvas (Esc)', title: 'Back to the canvas (Esc)' });
  close.append(svgIcon(document_, 'M3.5 3.5l9 9M12.5 3.5l-9 9'));
  stage = el(document_, 'div', { class: 'cv-focus-stage', 'data-focus-stage': '' });
  strip = el(document_, 'nav', { class: 'cv-focus-strip', 'aria-label': 'Cards' });
  const root = el(document_, 'div', { id: 'cv-focus', class: 'cv-focus', role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': 'cv-focus-title', hidden: '' },
    el(document_, 'div', { class: 'cv-focus-backdrop', 'data-focus-backdrop': '' }),
    el(document_, 'section', { class: 'cv-focus-panel' },
      el(document_, 'header', { class: 'cv-focus-head' },
        el(document_, 'span', { class: 'cv-focus-grip', 'aria-hidden': 'true' }),
        el(document_, 'div', { class: 'cv-focus-heading' },
          el(document_, 'p', { class: 'cv-focus-app', 'data-focus-app': '' }),
          el(document_, 'h2', { id: 'cv-focus-title', class: 'cv-focus-title', 'data-focus-title': '' })),
        el(document_, 'span', { class: 'cv-focus-pos', 'data-focus-pos': '', 'aria-live': 'polite' }),
        el(document_, 'button', { type: 'button', class: 'cv-secondary', 'data-focus-ask': '' }, 'Ask about this'),
        prev, next, close),
      stage,
      el(document_, 'div', { 'data-focus-ask-panel': '', hidden: '' }),
      strip));
  root.addEventListener('click', (event) => {
    const target = event.target as Element | null;
    if (target?.closest('[data-focus-ask]')) {
      focusAsk?.(session?.card ?? null, root.querySelector<HTMLElement>('[data-focus-ask-panel]'), true);
      return;
    }
    if (target?.closest('[data-focus-backdrop]')) {
      closeFocus();
      return;
    }
    if (target?.closest('[data-focus-close]')) {
      closeFocus();
      return;
    }
    const step = target?.closest<HTMLElement>('[data-focus-step]');
    if (step) {
      go(Number(step.dataset.focusStep));
      return;
    }
    const thumb = target?.closest<HTMLElement>('[data-focus-index]');
    if (thumb && session) show(Number(thumb.dataset.focusIndex));
  });
  // A horizontal swipe on the card walks the cards (not inside a table or a field).
  let start: { x: number; y: number; id: number } | null = null;
  stage.addEventListener('pointerdown', (event) => {
    const target = event.target as Element | null;
    if (event.pointerType === 'mouse' || target?.closest('.cv-table, input, select, textarea, button')) return;
    start = { x: event.clientX, y: event.clientY, id: event.pointerId };
  });
  stage.addEventListener('pointerup', (event) => {
    if (!start || event.pointerId !== start.id) return;
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    start = null;
    if (Math.abs(dx) > 64 && Math.abs(dx) > Math.abs(dy) * 1.5) go(dx < 0 ? 1 : -1);
  });
  stage.addEventListener('pointercancel', () => { start = null; });
  (document_.getElementById('cv-shell') ?? document_.body).append(root);
  return root;
}

/** The cards ← / → walk: the stack the card is in, its frame, or its app's cards on the canvas. */
function sequenceFor(id: string): string[] {
  if (standalone.has(id)) return [id];
  const stack = stackCardsOf(id);
  if (stack) return stack.cards.filter(visiblePart);
  const frame = frameCardsOf(id);
  if (frame) return frame.filter(visiblePart);
  const found = board.findCard(id);
  const ids = (found?.group.cards ?? []).map((card) => card.dataset.card ?? '').filter((card) => card && isOnBoard(card) && visiblePart(card));
  return ids.includes(id) ? ids : visiblePart(id) ? [id] : [];
}

function titleOf(card: HTMLElement | undefined): string {
  if (!card) return 'Card';
  return card.dataset.kind === 'app' ? 'App card' : card.getAttribute('aria-label') ?? 'Card';
}

function pending(card: HTMLElement | undefined): number {
  if (!card || card.dataset.kind !== 'records') return 0;
  return Number(card.dataset.pendingNow ?? card.dataset.waiting ?? '0') || 0;
}

function renderStrip(): void {
  if (!session || !strip || !documentRef) return;
  const document_ = documentRef;
  const total = session.ids.length;
  strip.replaceChildren(...session.ids.map((id, index) => {
    const card = cardOf(id);
    const title = titleOf(card);
    // A status view is a breakdown: drawn as a chart, not one number.
    const raw = card?.dataset.kind ?? '';
    const kind = raw === 'ledger' ? 'ledger' : raw === 'status' ? 'chart' : paneKind(raw);
    return el(document_, 'button', {
      type: 'button', class: 'cv-focus-thumb', 'data-focus-index': String(index), 'data-kind': kind, 'data-thumb': id,
      'aria-label': `Card ${index + 1} of ${total}: ${title}`, title,
    },
    el(document_, 'span', { class: 'cv-focus-thumb-art', 'data-kind': kind, 'aria-hidden': 'true' }),
    el(document_, 'span', { class: 'cv-focus-thumb-title' }, title),
    el(document_, 'span', { class: 'cv-focus-thumb-badge', 'data-thumb-badge': '', hidden: '' }));
  }));
  strip.hidden = total < 2;
  syncStrip();
}

/** The current card, the waiting badges and the "news" marks on the strip. */
function syncStrip(): void {
  if (!session || !strip) return;
  for (const thumb of strip.querySelectorAll<HTMLElement>('[data-focus-index]')) {
    const index = Number(thumb.dataset.focusIndex);
    const card = cardOf(thumb.dataset.thumb ?? '');
    if (index === session.index) thumb.setAttribute('aria-current', 'true');
    else thumb.removeAttribute('aria-current');
    const count = pending(card);
    const badge = thumb.querySelector<HTMLElement>('[data-thumb-badge]');
    if (badge) {
      badge.hidden = count === 0;
      badge.textContent = String(count);
      badge.title = `${count} waiting for your approval`;
    }
  }
}

function watch(): void {
  observer?.disconnect();
  if (!session || typeof MutationObserver === 'undefined') return;
  observer = new MutationObserver((records) => {
    for (const record of records) {
      const card = record.target as HTMLElement;
      if (record.attributeName === 'class' && card.classList.contains('is-live-updated') && card !== session?.card) {
        const thumb = strip?.querySelector<HTMLElement>(`[data-thumb="${CSS.escape(card.dataset.card ?? '')}"]`);
        thumb?.classList.remove('has-news');
        void thumb?.offsetWidth;
        thumb?.classList.add('has-news');
      }
    }
    syncStrip();
  });
  for (const id of session.ids) {
    const card = cardOf(id);
    if (card) observer.observe(card, { attributes: true, attributeFilter: ['data-pending-now', 'data-waiting', 'data-state', 'class'] });
  }
}

/** Puts the focused card back in its spot (or in the hidden board, if it came from there). */
function putBack(): void {
  if (!session?.card) return;
  const { card, placeholder } = session;
  delete card.dataset.focused;
  if (card.dataset.focusTabindex) {
    card.removeAttribute('tabindex');
    delete card.dataset.focusTabindex;
  }
  const restoreScroll = keepScroll(card);
  if (placeholder?.isConnected) placeholder.replaceWith(card);
  else board.park(card);
  placeholder?.remove();
  restoreScroll();
  session.card = null;
  session.placeholder = null;
}

function show(index: number): void {
  if (!session || !stage || !dialog || !documentRef) return;
  const total = session.ids.length;
  const next = ((index % total) + total) % total;
  const id = session.ids[next] ?? '';
  const card = cardOf(id);
  if (!card) return;
  putBack();
  session.index = next;
  const restoreScroll = keepScroll(card);
  let placeholder: HTMLElement | null = null;
  if (!card.closest('#cv-board')) {
    placeholder = el(documentRef, 'div', { class: 'cv-focus-placeholder', 'aria-hidden': 'true' }, 'In focus');
    placeholder.style.height = `${card.offsetHeight}px`;
    card.replaceWith(placeholder);
  }
  stage.replaceChildren(card);
  card.dataset.focused = 'true';
  restoreScroll();
  session.card = card;
  session.placeholder = placeholder;
  // Face and Stack park unshown components. Start their governed read only
  // after the same node is in the visible Focus stage, never while parked.
  if (!dialog.hidden) board.show(id);
  focusAsk?.(card, dialog.querySelector<HTMLElement>('[data-focus-ask-panel]'), false);
  const work = board.workOf(card) ?? '';
  const app = dialog.querySelector('[data-focus-app]');
  const own = standalone.get(id);
  if (app) app.textContent = own ? own.label : board.group(work)?.title ?? '';
  own?.onFocus?.();
  const title = dialog.querySelector('[data-focus-title]');
  if (title) title.textContent = titleOf(card);
  const pos = dialog.querySelector('[data-focus-pos]');
  if (pos) pos.textContent = total > 1 ? `${next + 1} / ${total}` : '';
  const onPage = frameCardsOf(id) !== null;
  const close = dialog.querySelector<HTMLElement>('[data-focus-close]');
  if (close) {
    const label = onPage ? 'Back to the page (Esc)' : 'Back to the canvas (Esc)';
    close.setAttribute('aria-label', label);
    close.title = label;
  }
  for (const step of dialog.querySelectorAll<HTMLButtonElement>('[data-focus-step]')) step.disabled = total < 2;
  syncStrip();
  strip?.querySelector<HTMLElement>(`[data-focus-index="${next}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  try {
    history.replaceState(history.state, '', `#focus=${id}`);
  } catch {
    // the deep link is a convenience
  }
}

function go(step: number): void {
  if (!session || session.ids.length < 2) return;
  show(session.index + step);
  board.announce(`${titleOf(session.card ?? undefined)}, card ${session.index + 1} of ${session.ids.length}.`);
}

/** Opens card `id` in focus (it must be on the canvas). */
export function openFocus(id: string, opener: HTMLElement | null = null): boolean {
  const document_ = documentRef;
  if (!document_ || !visiblePart(id) || !((board.findCard(id) && isOnBoard(id)) || standalone.get(id)?.card.isConnected)) return false;
  const ids = sequenceFor(id);
  if (!ids.length) return false;
  dialog ??= build(document_);
  const wasHidden = dialog.hidden;
  if (session) putBack();
  session = { ids, index: Math.max(0, ids.indexOf(id)), card: null, placeholder: null, opener: opener ?? (document_.activeElement as HTMLElement | null) };
  renderStrip();
  show(session.index);
  dialog.hidden = false;
  if (wasHidden && session.card) board.show(session.card.dataset.card ?? id);
  for (const selector of INERT) document_.querySelector<HTMLElement>(selector)?.setAttribute('inert', '');
  document_.getElementById('cv-shell')?.classList.add('is-focus-open');
  watch();
  dialog.querySelector<HTMLElement>('[data-focus-close]')?.focus({ preventScroll: true });
  const onPage = frameCardsOf(session.card?.dataset.card ?? '') !== null;
  board.announce(onPage
    ? `${titleOf(session.card ?? undefined)} in focus. Left and right arrows walk the parts; Esc returns to the page.`
    : `${titleOf(session.card ?? undefined)} in focus. Left and right arrows walk the cards; Esc returns to the canvas.`);
  return true;
}

export function closeFocus(): void {
  if (!session || !dialog || !documentRef) return;
  const card = session.card;
  const opener = session.opener;
  putBack();
  observer?.disconnect();
  session = null;
  focusAsk?.(null, null, false);
  const askPanel = dialog.querySelector<HTMLElement>('[data-focus-ask-panel]');
  if (askPanel) askPanel.hidden = true;
  dialog.hidden = true;
  for (const selector of INERT) documentRef.querySelector<HTMLElement>(selector)?.removeAttribute('inert');
  documentRef.getElementById('cv-shell')?.classList.remove('is-focus-open');
  try {
    if (location.hash.startsWith('#focus=')) history.replaceState(history.state, '', `${location.pathname}${location.search}`);
  } catch {
    // the deep link is a convenience
  }
  // Focus returns to the card (its focus button), else to what opened focus.
  const back = card && card.isConnected && !card.closest('#cv-board')
    ? card.querySelector<HTMLElement>('[data-focus-card]')
    : opener?.isConnected ? opener : card ? stackCardsOf(card.dataset.card ?? '')?.item ?? null : null;
  back?.focus({ preventScroll: true });
  board.announce(card?.closest('.cv-unite') ? 'Back to the page.' : 'Back to the canvas.');
}

/** F on a selected canvas item: a card, a stack's top card, or the frame's last touched card. */
export function focusFromItem(item: HTMLElement | null, opener: HTMLElement | null = null): boolean {
  if (!item) return false;
  if (appViewOf(item)) {
    const card = selectedAppCard(item);
    return card ? openFocus(card.dataset.card ?? '', opener) : false;
  }
  if (isUniteItem(item)) {
    const pointed = lastPointed && item.contains(lastPointed) ? lastPointed : item.querySelector<HTMLElement>('.cv-card[data-card]');
    return openFocus(pointed?.dataset.card ?? '');
  }
  if (item.classList.contains('cv-item-stack')) {
    return openFocus(item.querySelector<HTMLElement>('.cv-stack-top > .cv-card')?.dataset.card ?? '');
  }
  if (item.dataset.group) return openFocus(item.dataset.instanceId ?? '');
  const own = item.querySelector<HTMLElement>('.cv-card[data-card]');
  return own && standalone.has(own.dataset.card ?? '') ? openFocus(own.dataset.card ?? '') : false;
}

/**
 * Everything the browser's Tab stops on inside a card: the dialog's list plus
 * editable text, media controls and embedded frames (APP-151 review).
 */
const TAB_STOPS = `${FOCUSABLE}, [contenteditable]:not([contenteditable="false"]), audio[controls], video[controls], iframe`;

/** A stop's tabindex as the browser reads it; no attribute is the natural 0. */
function tabOrder(node: HTMLElement): number {
  const raw = node.getAttribute('tabindex');
  const value = raw === null ? 0 : Number.parseInt(raw, 10);
  return Number.isFinite(value) ? value : 0;
}

/**
 * The focused card's own controls, in the browser's Tab order: positive
 * tabindex first (lowest first, then page order), then the rest in page order.
 */
function tabStops(card: HTMLElement): HTMLElement[] {
  return Array.from(card.querySelectorAll<HTMLElement>(TAB_STOPS))
    .filter((node) => node.getClientRects().length > 0)
    .map((node, at) => ({ node, at, order: tabOrder(node) }))
    .filter((stop) => stop.order >= 0)
    .sort((a, b) => (a.order > 0 ? a.order : Infinity) - (b.order > 0 ? b.order : Infinity) || a.at - b.at)
    .map((stop) => stop.node);
}

/** Keyboard focus on the card itself (a component without controls is still a stop). */
function focusCard(card: HTMLElement): void {
  if (!card.hasAttribute('tabindex')) {
    card.setAttribute('tabindex', '-1');
    card.dataset.focusTabindex = 'added';
  }
  card.focus({ preventScroll: true });
}

/**
 * APP-151: which way Tab crosses to another component of the app (-1, 1), or
 * 0 when it stays inside this one or the app has no part that way (the
 * dialog's own controls take it, as before). Only from inside the card.
 */
export function partStep(stops: readonly unknown[], active: unknown, card: unknown, back: boolean, index: number, total: number): -1 | 0 | 1 {
  const edge = back
    ? active === card || active === stops[0]
    : stops.length === 0 ? active === card : active === stops[stops.length - 1];
  if (!edge) return 0;
  const next = index + (back ? -1 : 1);
  return next < 0 || next >= total ? 0 : back ? -1 : 1;
}

function tabAcrossParts(event: KeyboardEvent): boolean {
  if (!session?.card || !documentRef || event.altKey || event.ctrlKey || event.metaKey) return false;
  const card = session.card;
  const active = documentRef.activeElement;
  if (!active || !card.contains(active)) return false;
  const step = partStep(tabStops(card), active, card, event.shiftKey, session.index, session.ids.length);
  if (!step) return false;
  event.preventDefault();
  event.stopImmediatePropagation();
  go(step);
  if (!session.card) return true;
  // Land on the part's content: its focus button does nothing while it is in focus.
  const stops = tabStops(session.card).filter((node) => !node.matches('[data-focus-card]'));
  const target = step < 0 ? stops[stops.length - 1] : stops[0];
  if (target) target.focus({ preventScroll: true });
  else focusCard(session.card);
  return true;
}

function isAppItem(item: HTMLElement): boolean {
  return Boolean(appViewOf(item)) || isUniteItem(item) || Boolean(item.dataset.group) || item.classList.contains('cv-item-stack');
}

/**
 * APP-151: a middle click on an app's component opens it in focus, on an app
 * its selected component. A widget, a folder or empty canvas opens nothing.
 */
export function focusFromPointer(target: Element | null): boolean {
  if (!target || session || !documentRef) return false;
  const card = target.closest<HTMLElement>('.cv-card[data-card]');
  const id = card?.dataset.card ?? '';
  const item = target.closest<HTMLElement>('.widget-instance');
  const opened = card && board.findCard(id)
    ? openFocus(id, card)
    : item && isAppItem(item) ? focusFromItem(item, item) : false;
  const opening = opened ? focusedCard() : null;
  if (opening) focusCard(opening);
  return opened;
}

function onKey(event: KeyboardEvent): void {
  if (!session || !dialog || event.isComposing || modalAbove()) return;
  if (event.key === 'Escape') {
    if (event.defaultPrevented) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    closeFocus();
    return;
  }
  if (event.key === 'Tab') {
    if (tabAcrossParts(event)) return;
    trapTab(event, dialog);
    return;
  }
  if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !eventOriginatesInTextEntry(event) && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
    event.preventDefault();
    event.stopImmediatePropagation();
    go(event.key === 'ArrowRight' ? 1 : -1);
  }
}

/** Wires focus mode once (after the board, stacks and unite). */
export function startFocus(document_: Document): void {
  if (documentRef) return;
  documentRef = document_;
  document_.addEventListener('keydown', onKey, true);
  // The board turns a middle press released without a pan into this event.
  document_.addEventListener(MIDDLE_CLICK_EVENT, (event) => {
    focusFromPointer((event as CustomEvent<{ target?: Element }>).detail?.target ?? null);
  });
  document_.addEventListener('pointerdown', (event) => {
    const card = (event.target as Element | null)?.closest<HTMLElement>('.cv-card[data-card]');
    if (card) lastPointed = card;
  }, true);
  document_.addEventListener('click', (event) => {
    const target = event.target as Element | null;
    const button = target?.closest<HTMLElement>('[data-focus-card]');
    if (button) {
      const card = button.closest<HTMLElement>('.cv-card[data-card]');
      if (card && card !== session?.card) openFocus(card.dataset.card ?? '', button);
      return;
    }
    const frameFocus = target?.closest<HTMLElement>('[data-unite-focus]');
    if (frameFocus) {
      focusFromItem(frameFocus.closest<HTMLElement>('.cv-item-unite'), frameFocus);
    }
  });
  const preferences = () => {
    if (!session?.card) return;
    const current = session.card.dataset.card ?? '';
    const ids = sequenceFor(current);
    if (!visiblePart(current) || !ids.length) { closeFocus(); return; }
    session.ids = ids; session.index = Math.max(0, ids.indexOf(current)); renderStrip();
    const pos = dialog?.querySelector('[data-focus-pos]');
    if (pos) pos.textContent = ids.length > 1 ? `${session.index + 1} / ${ids.length}` : '';
    for (const step of dialog?.querySelectorAll<HTMLButtonElement>('[data-focus-step]') ?? []) step.disabled = ids.length < 2;
  };
  document_.addEventListener('forma:app-view-preferences', preferences);
  document_.defaultView?.addEventListener('storage', preferences);
  onBoardSettled(() => {
    const match = location.hash.match(/^#focus=([A-Za-z0-9_-]{1,96})$/);
    if (match?.[1]) openFocus(match[1]);
  });
}
