// The island's only data read: `POST /v1/work/{app}/{work}/queries/{view}`
// (APP-012), same-origin, parameters in the body. The server authorizes,
// executes, builds the receipt and re-authorizes the release; this module
// only maps its answer onto the card. A response that is not a released
// result with a receipt shows no number (ADR-011 I3). Two runs are in flight
// at a time (the engine admits two per organization); a 429 waits its
// `Retry-After` and retries, showing busy meanwhile.
import { released, renderNoValue, renderReleased } from './render';
import type { Fetch } from './live';
import { acceptOrganization, linkFor, mismatch, type Link } from './linked';
import { gap, nearestFirst, type Seen } from './nearest';

export type Parameters = { window?: { start: string; end: string }; destination?: string };

const MAX_IN_FLIGHT = 2;
const MAX_BUSY_RETRIES = 3;
// APP-198: a `409 stale` answer (the list changed while the view computed,
// twice over) is "Updating…" and a re-read, not a denial.
const MAX_STALE_RETRIES = 3;
// APP-243: a free slot goes to the waiting card nearest the viewport (`nearest.ts`).
const slot = nearestFirst(MAX_IN_FLIGHT);

/**
 * APP-243: how far a card is from what the member sees now (0: on screen).
 * The canvas viewport when the page has one, otherwise the window. Read when
 * a slot frees, so it follows the camera; `seen` holds the viewport box for
 * that one pick, so it is found and measured once however many cards wait.
 */
export function cardGap(card: HTMLElement, seen: Seen = new Map()): number {
  const document_ = card.ownerDocument;
  let screen = seen.get(document_);
  if (!screen) {
    const view = document_.querySelector<HTMLElement>('[data-forma-canvas-viewport]')?.getBoundingClientRect();
    const window_ = document_.defaultView;
    screen = view && view.width > 0 && view.height > 0
      ? { left: view.left, top: view.top, right: view.right, bottom: view.bottom }
      : { left: 0, top: 0, right: window_?.innerWidth ?? 0, bottom: window_?.innerHeight ?? 0 };
    seen.set(document_, screen);
  }
  return gap(screen, card.getBoundingClientRect());
}

/** `datetime-local` text as the contract's UTC timestamp (`routes::form_timestamp`). */
export function timestamp(value: string): string | null {
  const trimmed = value.trim();
  if (trimmed.length === 16) return `${trimmed}:00Z`;
  if (trimmed.length === 19) return `${trimmed}Z`;
  if (trimmed.length === 20 && trimmed.endsWith('Z')) return trimmed;
  return null;
}

/**
 * The window form's parameters: both bounds or neither (neither: the view
 * computes over the whole bound revision and its receipt records no window);
 * `null` when the form is not acceptable.
 */
export function parametersOf(form: HTMLFormElement | null, read: (input: HTMLInputElement) => string = (input) => input.value): Parameters | null {
  if (!form) return {};
  const field = (name: string) => {
    const input = form.elements.namedItem(name) as HTMLInputElement | null;
    return input ? read(input) : '';
  };
  const [start, end, destination] = [field('window_start'), field('window_end'), field('destination').trim()];
  const parameters: Parameters = {};
  if (start || end) {
    const [from, to] = [timestamp(start), timestamp(end)];
    if (!from || !to || from >= to) return null;
    parameters.window = { start: from, end: to };
  }
  if (destination) parameters.destination = destination;
  return parameters;
}

/**
* APP-025: the parameters the server rendered the form with (each input's
 * `value` attribute), which are the ones its server-run views used.
 */
export function serverParametersOf(form: HTMLFormElement | null): Parameters | null {
  return parametersOf(form, (input) => input.defaultValue);
}

/**
 * The group's parameters as `card` takes them (`routes::view_parameters`,
 * APP-020 review): a card whose view declares its own window
 * (`data-own-window`) runs over that window. The server refuses a window
 * parameter for it, so none is sent; the destination filter still is.
 */
export function parametersFor(card: HTMLElement, parameters: Parameters): Parameters {
  if (card.dataset.ownWindow !== 'true' || !parameters.window) return parameters;
  return parameters.destination ? { destination: parameters.destination } : {};
}

const NO_NUMBER = 'No number is shown.';
const WINDOW = 'That time range isn’t valid: the start must come before the end.';
function failure(status: number, code: string): [string, string, string] {
  if (status === 404) return ['denied', 'denied', 'You don’t have access to this card.'];
  if (status === 409 && code === 'stale') {
    return ['failed', 'stale', 'This list keeps changing. Try again in a moment.'];
  }
  if (status === 422 && code === 'narrow_the_query') {
    return ['failed', 'failed', 'Too much data for one card. Narrow the time range.'];
  }
  // APP-021: a condition of the data, not a calculation that is unsupported.
  if (status === 422 && code === 'unknown_value_in_aggregate') {
    return ['failed', 'failed', `This card adds up a value that is empty in the data. ${NO_NUMBER}`];
  }
  if (status === 422 && code === 'ratio_zero_denominator') {
    return ['failed', 'failed', `This card would divide by zero. ${NO_NUMBER}`];
  }
  if (status === 422 && code === 'query_refused') {
    return ['failed', 'failed', 'This card uses a calculation that isn’t supported yet.'];
  }
  if (status === 422) return ['failed', 'failed', WINDOW];
  if (status === 503 && code === 'source_unavailable') {
    return ['failed', 'failed', 'This card’s data isn’t available right now.'];
  }
  return ['failed', 'failed', 'This card couldn’t load.'];
}

const sleep = (seconds: number) => new Promise((resolve) => setTimeout(resolve, seconds * 1000));

/**
 * Runs one view card; a newer run of the same card supersedes this one (its
 * answer is dropped). `request`: the read; a live hint's run passes one that
 * tries a 503 or a network error once more (APP-195). `link` (APP-025): the
 * work's filter epoch and context this run was dispatched for; the run
 * carries the epoch, its answer is dropped once the work's filter changes,
 * and a receipt for any other epoch, work, view, organization, destination
 * or window shows no number.
 */
export async function runView(card: HTMLElement, parameters: Parameters, request: Fetch = (input, init) => fetch(input, init), link?: Link): Promise<void> {
  const url = card.dataset.query;
  if (!url || !url.startsWith('/v1/work/')) return;
  const epoch = String(Number(card.dataset.epoch ?? '0') + 1);
  card.dataset.epoch = epoch;
  const current = () => card.dataset.epoch === epoch && (link?.current() ?? true);
  // APP-020 with APP-025: a card with its own window is sent no window, and
  // its receipt records none, so its link expects none; the work's filter
  // epoch (which the group's window still moves) and destination still apply.
  const taken = parametersFor(card, parameters);
  const expected = link && taken !== parameters ? { ...link, window: null } : link;
  const sent = link ? { ...taken, filter_epoch: link.epoch } : taken;
  renderNoValue(card, 'loading', 'loading', 'Loading…');
  for (let attempt = 0; ; attempt += 1) {
    let response: Response | null;
    try {
      // APP-113: a run superseded while it waited for a slot never fetches.
      response = await slot(() => (current()
        ? request(url, {
          method: 'POST',
          credentials: 'same-origin',
          cache: 'no-store',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ parameters: sent }),
        })
        : Promise.resolve(null)), (seen) => cardGap(card, seen));
    } catch {
      if (current()) renderNoValue(card, 'failed', 'failed', 'This card couldn’t load. Check your connection.');
      return;
    }
    if (!response || !current()) return;
    if (response.status === 429 && attempt < MAX_BUSY_RETRIES) {
      const wait = Math.min(10, Math.max(1, Number(response.headers.get('retry-after')) || 2));
      renderNoValue(card, 'loading', 'busy', 'Busy. Trying again in a moment…');
      await sleep(wait);
      if (!current()) return;
      continue;
    }
    if (response.status === 429) {
      renderNoValue(card, 'failed', 'busy', 'Still busy. Try again in a few seconds.');
      return;
    }
    const body: unknown = await response.json().catch(() => null);
    if (!current()) return;
    if (response.ok) {
      const result = released(body);
      const why = result && expected ? mismatch(expected, result.receipt) : null;
      if (!result) renderNoValue(card, 'failed', 'failed', `This result came without its proof. ${NO_NUMBER}`);
      else if (why === 'organization') renderNoValue(card, 'denied', 'denied', `This app now answers for another organization. Reload the page to see it. ${NO_NUMBER}`);
      else if (why) renderNoValue(card, 'failed', 'failed', `This answer was for another filter or app, so it isn’t shown. ${NO_NUMBER}`);
      else {
        if (link) acceptOrganization(link.work, result.receipt.organization_id);
        renderReleased(card, result);
      }
      return;
    }
    const code = typeof body === 'object' && body !== null && typeof (body as { code?: unknown }).code === 'string'
      ? (body as { code: string }).code
      : '';
    // APP-198: the list moved while the view computed (the server already
    // captured it once more): show "Updating…" and read again, never "no access".
    if (response.status === 409 && code === 'stale' && attempt < MAX_STALE_RETRIES) {
      renderNoValue(card, 'loading', 'stale', 'Updating…');
      await sleep(1);
      if (!current()) return;
      continue;
    }
    const [state, badge, message] = failure(response.status, code);
    renderNoValue(card, state, badge, message);
    return;
  }
}

/**
 * APP-025: runs every view card of one work (`app`, `work`) at the work's
 * filter epoch for `parameters`: a changed window or destination starts the
 * next epoch, and every answer of an earlier one is dropped on arrival.
 */
export function runLinked(app: string, work: string, cards: HTMLElement[], parameters: Parameters, request?: Fetch): Promise<void>[] {
  return cards.map((card) => runView(card, parameters, request, linkFor(app, work, card.dataset.view ?? '', parameters)));
}
