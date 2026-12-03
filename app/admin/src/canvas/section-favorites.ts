// APP-150: favorite sections, and a way to go to one. A section is a place
// the member returns to: a view of the canvas (a camera spot) or a part of an
// app page (a component of that page, or the page itself; APP-142). The marks
// are view layout: this member's, in this browser only, never a grant, never
// shared and never sent to the server. Ids and numbers only, plus the name
// shown in the list. Going to one moves the view; it creates nothing and
// changes no data.
//
// This is not the create-app modal's template favorites (APP-141,
// `create-app.ts`, key `forma.canvas.create-favorites.v1`): a different list
// under a different key, and neither module reads the other's.
import { isUuid } from './ids';

export type ViewSection = { id: string; kind: 'view'; name: string; panX: number; panY: number; zoom: number };
/** `card` is empty when the mark is the whole app page. */
export type PartSection = { id: string; kind: 'part'; name: string; app: string; work: string; card: string };
export type FavoriteSection = ViewSection | PartSection;
/** A place without its id and name: what makes two marks the same mark. */
export type SectionPlace = Omit<ViewSection, 'id' | 'name'> | Omit<PartSection, 'id' | 'name'>;

export const SECTIONS_KEY_PREFIX = 'forma.canvas.sections.v1';
export const MAX_SECTIONS = 24;
const MEMBER = /^[0-9a-f]{16}$/;
const ID = /^[a-z0-9]{4,24}$/;
const CARD = /^[A-Za-z0-9_-]{1,96}$/;
const NAME_MAX = 80;

export const sectionsKey = (member: string): string | null => MEMBER.test(member) ? `${SECTIONS_KEY_PREFIX}:${member}` : null;
const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value);
const cleanName = (value: unknown): string => typeof value === 'string' ? value.replace(/\s+/g, ' ').trim().slice(0, NAME_MAX) : '';

function admit(value: unknown): FavoriteSection | null {
  if (!value || typeof value !== 'object') return null;
  const entry = value as Record<string, unknown>;
  const name = cleanName(entry.name);
  if (typeof entry.id !== 'string' || !ID.test(entry.id) || !name) return null;
  if (entry.kind === 'view') {
    if (!finite(entry.panX) || !finite(entry.panY) || !finite(entry.zoom) || entry.zoom <= 0) return null;
    return { id: entry.id, kind: 'view', name, panX: entry.panX, panY: entry.panY, zoom: entry.zoom };
  }
  if (entry.kind === 'part') {
    if (typeof entry.app !== 'string' || !isUuid(entry.app) || typeof entry.work !== 'string' || !isUuid(entry.work)) return null;
    const card = typeof entry.card === 'string' ? entry.card : '';
    if (card && !CARD.test(card)) return null;
    return { id: entry.id, kind: 'part', name, app: entry.app, work: entry.work, card };
  }
  return null;
}

/** The stored marks, or null when there is no member or storage is blocked (nothing to read). */
function readStored(member: string): FavoriteSection[] | null {
  const key = sectionsKey(member);
  if (!key) return null;
  let text: string | null;
  try {
    text = localStorage.getItem(key);
  } catch {
    return null;
  }
  let stored: unknown;
  try {
    stored = text ? JSON.parse(text) : [];
  } catch {
    return [];
  }
  if (!Array.isArray(stored)) return [];
  const seen = new Set<string>();
  return stored.slice(-MAX_SECTIONS).flatMap((value) => {
    const section = admit(value);
    if (!section || seen.has(section.id)) return [];
    seen.add(section.id);
    return [section];
  });
}

/** This member's marks in this browser, oldest first. Blocked storage or bad rows give fewer marks, never an error. */
export function loadSections(member: string): FavoriteSection[] {
  return readStored(member) ?? [];
}

/**
 * The marks as stored now, which another tab may have changed since `held`
 * was read; `held` when there is nothing to read (blocked storage, no member).
 */
export function currentSections(member: string, held: readonly FavoriteSection[]): FavoriteSection[] {
  return readStored(member) ?? [...held];
}

/**
 * One change to the list: reads it again, applies `change` and saves what it
 * returns (null saves nothing). Starting from the stored list keeps a mark
 * made or removed in another tab since this one loaded (APP-150 review).
 */
export function editSections<T>(
  member: string,
  held: readonly FavoriteSection[],
  change: (current: FavoriteSection[]) => { sections: FavoriteSection[] | null; value: T },
): { sections: FavoriteSection[]; value: T } {
  const current = currentSections(member, held);
  const { sections, value } = change(current);
  if (sections) saveSections(member, sections);
  return { sections: sections ?? current, value };
}

export function saveSections(member: string, sections: readonly FavoriteSection[]): void {
  const key = sectionsKey(member);
  if (!key) return;
  try {
    localStorage.setItem(key, JSON.stringify(sections.slice(-MAX_SECTIONS)));
  } catch {
    // View layout only: unavailable storage just means no saved marks.
  }
}

/** The same place as `section` already in `sections` (the same app part, or the same camera spot). */
export function sameSection(sections: readonly FavoriteSection[], section: SectionPlace): FavoriteSection | null {
  return sections.find((row) => {
    if (row.kind !== section.kind) return false;
    if (row.kind === 'part' && section.kind === 'part') return row.app === section.app && row.work === section.work && row.card === section.card;
    // Whole pixels and hundredths of zoom: a sub-pixel pan is the same view.
    if (row.kind === 'view' && section.kind === 'view') return Math.round(row.panX) === Math.round(section.panX) && Math.round(row.panY) === Math.round(section.panY) && Math.round(row.zoom * 100) === Math.round(section.zoom * 100);
    return false;
  }) ?? null;
}

/** Adds a mark at the end (a full list drops its oldest). A place already marked is not added twice. */
export function addSection(sections: readonly FavoriteSection[], section: FavoriteSection): { sections: FavoriteSection[]; added: boolean } {
  const admitted = admit(section);
  if (!admitted || sameSection(sections, admitted) || sections.some((row) => row.id === admitted.id)) return { sections: [...sections], added: false };
  return { sections: [...sections, admitted].slice(-MAX_SECTIONS), added: true };
}

/** Removes only the mark. The section and whatever it shows stay where they are. */
export function removeSection(sections: readonly FavoriteSection[], id: string): FavoriteSection[] {
  return sections.filter((row) => row.id !== id);
}

/**
 * "The selected part" after a press: the app part pressed; nothing after a
 * press elsewhere on an app (its header or page background), which means the
 * whole app; unchanged after a press outside every app.
 */
export function partAfterPress(target: Element | null, last: HTMLElement | null): HTMLElement | null {
  const app = target?.closest('.cv-item-unite');
  if (!target || !app) return last;
  const card = target.closest<HTMLElement>('.cv-card[data-card]');
  return card && app.contains(card) ? card : null;
}

/** "Canvas view N": the lowest number no view mark uses. */
export function nextViewName(sections: readonly FavoriteSection[]): string {
  const used = new Set(sections.flatMap((row) => {
    const match = row.kind === 'view' ? /^Canvas view (\d+)$/.exec(row.name) : null;
    return match ? [Number(match[1])] : [];
  }));
  let number = 1;
  while (used.has(number)) number += 1;
  return `Canvas view ${number}`;
}

export function newSectionId(random: () => number = Math.random): string {
  let id = '';
  while (id.length < 10) id += Math.floor(random() * 36).toString(36);
  return id;
}

/** What going to a section needs from the canvas. Nothing here writes data. */
export type SectionNavigator = {
  restoreCamera: (camera: { panX: number; panY: number; zoom: number }) => void;
  /** The page's canvas item when `work` of `app` is on the canvas, else null. */
  pageOf: (app: string, work: string) => { item: HTMLElement; mode: 'face' | 'stack' | 'open' } | null;
  /** Shows the page in Open view (view layout only). */
  openPage: (app: string, work: string) => Promise<unknown>;
  centerItem: (item: HTMLElement) => void;
  /** Scrolls the page to the part; false when the part is not shown on the page. */
  revealPart: (item: HTMLElement, card: string) => boolean;
  flash: (item: HTMLElement) => void;
};

/** Moves the view to `section` and returns the status line. */
export async function goToSection(section: FavoriteSection, canvas: SectionNavigator): Promise<string> {
  if (section.kind === 'view') {
    canvas.restoreCamera({ panX: section.panX, panY: section.panY, zoom: section.zoom });
    return `Moved to ${section.name}.`;
  }
  const page = canvas.pageOf(section.app, section.work);
  if (!page) return `${section.name} is not on your canvas now. Open its app from the Library, then choose it again.`;
  if (section.card && page.mode !== 'open') await canvas.openPage(section.app, section.work);
  const current = canvas.pageOf(section.app, section.work) ?? page;
  canvas.centerItem(current.item);
  if (section.card && current.mode !== 'open') {
    canvas.flash(current.item);
    return `Moved to the app, but its page could not be opened. Choose ${section.name} again to try once more.`;
  }
  if (section.card && !canvas.revealPart(current.item, section.card)) {
    canvas.flash(current.item);
    return `Moved to the app. ${section.name} is not shown on its page now.`;
  }
  canvas.flash(current.item);
  return `Moved to ${section.name}.`;
}
