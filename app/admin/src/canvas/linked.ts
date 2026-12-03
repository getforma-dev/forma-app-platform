// APP-025: the linked views of one saved work share one filter (its window
// and destination) at one filter epoch (design §§6.5, 8; R7; C06, P02).
//
// A work's epoch increases on every change of that filter: a new window, a
// destination selected in a view, the destination cleared. Every view run
// carries the epoch it was dispatched at; an answer is shown only while the
// work is still at that epoch and only when its receipt is for exactly that
// run: the same filter epoch, organization, app, work and view, and the same
// destination and window parameters. Anything else (a late answer from an
// earlier filter, another work, or an organization the page no longer
// shows) is discarded, so the linked views never present numbers from two
// filters or two contexts at once. The browser computes nothing here: it
// compares what it sent with what the receipt says ran.

export type LinkWindow = { start: string; end: string };
export type LinkFilter = { window?: LinkWindow; destination?: string };

/** What one view run was dispatched for. */
export type Link = {
  epoch: number;
  app: string;
  work: string;
  view: string;
  /**
   * The organization this work's accepted answers came from, read when an
   * answer arrives (not when the run was sent); null until one is accepted.
   */
  organization(): string | null;
  destination: string | null;
  window: LinkWindow | null;
  /** The work is still at this epoch (no filter change since dispatch). */
  current(): boolean;
};

type State = { epoch: number; key: string | null; organization: string | null };
const works = new Map<string, State>();

function state(work: string): State {
  let found = works.get(work);
  if (!found) { found = { epoch: 0, key: null, organization: null }; works.set(work, found); }
  return found;
}

function keyOf(filter: LinkFilter): string {
  return JSON.stringify([filter.window?.start ?? null, filter.window?.end ?? null, filter.destination ?? null]);
}

/**
 * The work's filter epoch for `filter`: the same filter keeps the epoch (a
 * live re-run, a card placed later); any change increments it. Epoch 0 is
 * the filter the server rendered the work's views with (`adoptServerViews`),
 * or, when the page took no server filter in hand, the first one it runs.
 */
export function epochFor(work: string, filter: LinkFilter): number {
  const current = state(work);
  const key = keyOf(filter);
  if (current.key === null) current.key = key;
  else if (current.key !== key) { current.key = key; current.epoch += 1; }
  return current.epoch;
}

/** The work's current epoch; 0 before the page ran any of its views. */
export function currentEpoch(work: string): number {
  return works.get(work)?.epoch ?? 0;
}

type ViewCard = { dataset: Record<string, string | undefined> };
const shows = (card: ViewCard) => card.dataset.state === 'ready' || card.dataset.state === 'empty';

/**
 * Takes in hand the views the server rendered for `work` with `filter` (the
 * window form's server values; null when they are not a valid filter). The
 * first time, that filter becomes the work's epoch 0. Each view the server
 * already answered is stamped with the epoch of the filter it shows; when
 * the work has since moved to another filter (or the server's filter is not
 * known), the view stays unstamped and `dueViews` runs it again.
 */
export function adoptServerViews(work: string, filter: LinkFilter | null, cards: ViewCard[]): void {
  if (filter === null) return;
  const current = state(work);
  const key = keyOf(filter);
  if (current.key === null) current.key = key;
  if (current.key !== key) return;
  for (const card of cards) {
    if (shows(card) && card.dataset.filterEpoch === undefined) card.dataset.filterEpoch = String(current.epoch);
  }
}

/**
 * Which of `cards` (views of `work` about to be shown) must run for
 * `filter`: 'all' when the filter changed since the work's last run (every
 * linked view refreshes), otherwise each card that shows no answer yet and
 * each that shows an answer of another epoch, or of no known epoch.
 */
export function dueViews<T extends ViewCard>(work: string, filter: LinkFilter, cards: T[]): 'all' | T[] {
  const before = currentEpoch(work);
  const epoch = epochFor(work, filter);
  if (epoch !== before) return 'all';
  return cards.filter((card) => !shows(card) || card.dataset.filterEpoch !== String(epoch));
}

/** A run of `view` of `work` at the work's epoch for `filter`. */
export function linkFor(app: string, work: string, view: string, filter: LinkFilter): Link {
  const epoch = epochFor(work, filter);
  return {
    epoch, app, work, view,
    organization: () => state(work).organization,
    destination: filter.destination ?? null,
    window: filter.window ?? null,
    current: () => currentEpoch(work) === epoch,
  };
}

/** Keeps the organization of a work's first accepted answer; later answers must match it. */
export function acceptOrganization(work: string, organization: unknown): void {
  const current = state(work);
  if (current.organization === null && typeof organization === 'string' && organization) current.organization = organization;
}

/** Forgets every work's epoch and organization (tests, and a page that leaves). */
export function resetLinks(): void {
  works.clear();
}

function parameter(receipt: Record<string, unknown>, id: string): string | null {
  const list = Array.isArray(receipt.parameters) ? receipt.parameters : [];
  for (const item of list) {
    if (!item || typeof item !== 'object') continue;
    const entry = item as { field_id?: unknown; value?: { value?: unknown } };
    if (entry.field_id === id) return typeof entry.value?.value === 'string' ? entry.value.value : null;
  }
  return null;
}

/**
 * Why a released answer does not belong to the run `link` describes, or
 * null when it does: `filter_epoch`, `context` (app, work or view),
 * `organization`, `destination` or `window`.
 */
export function mismatch(link: Link, receipt: Record<string, unknown>): string | null {
  if (receipt.filter_epoch !== link.epoch) return 'filter_epoch';
  if (receipt.app_id !== link.app || receipt.work_id !== link.work || receipt.view_id !== link.view) return 'context';
  const organization = link.organization();
  if (organization !== null && receipt.organization_id !== organization) return 'organization';
  if (parameter(receipt, 'destination') !== link.destination) return 'destination';
  if (parameter(receipt, 'window_start') !== (link.window?.start ?? null) || parameter(receipt, 'window_end') !== (link.window?.end ?? null)) return 'window';
  return null;
}

/** The scope line the query route attaches (`query::scope`), or null when absent or malformed. */
export type Scope = {
  scope_text: string; units_text: string; denominator_text: string; destination: string | null;
  /** The view's input has a destination field, so it can be filtered by destination. */
  filterable: boolean;
};
export function scopeOf(value: unknown): Scope | null {
  if (!value || typeof value !== 'object') return null;
  const scope = value as Record<string, unknown>;
  const texts = ['scope_text', 'units_text', 'denominator_text'] as const;
  if (!texts.every((key) => typeof scope[key] === 'string' && (scope[key] as string).length <= 600)) return null;
  const destination = typeof scope.destination === 'string' ? scope.destination : null;
  return { scope_text: scope.scope_text as string, units_text: scope.units_text as string, denominator_text: scope.denominator_text as string, destination, filterable: scope.filterable === true };
}
