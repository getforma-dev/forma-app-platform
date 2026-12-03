// APP-108 (ADR-011 pitch): the boxes routes as typed client calls. Every
// answer is judged here before any module uses it: ids must be UUIDs, kinds
// and types closed sets, strings strings; anything else is dropped. Bodies are
// JSON (or one multipart part for an upload); data never travels in a URL
// beyond the ids. Refusals come back as the server's neutral code, shown
// through `refusalText`.
import { amount } from './display';
import { isUuid } from './ids';
import { DAILY_LIMIT_CODE, DAILY_LIMIT_MESSAGE, MEMBER_DAILY_LIMIT_MESSAGE } from './daily-limit';

/**
 * The member-facing noun (Victor, 2026-10-30): "Folder" everywhere on the
 * canvas; code, ids and API paths keep "box". Change the word here only.
 */
export const NOUN = 'Folder';
export const noun = NOUN.toLowerCase();
export const NOUN_PLURAL = `${NOUN}s`;
export const nouns = NOUN_PLURAL.toLowerCase();
/** `/folder` and its aliases: adding a word is one entry here. */
export const FOLDER_COMMAND = noun;
export const FOLDER_ALIASES = ['storage', 'box', 'boxes', 'folders'];

/** An instruction that only asks for a brief (no build words). */
const BRIEF_WORDS = /\b(brief|explain|summari[sz]e|summary|what'?s in|what is in|overview)\b/i;
const BUILD_WORDS = /\b(build|app|apps|make|create|generate|dashboard|tracker|chart)\b/i;
export function wantsBrief(instruction: string): boolean {
  return BRIEF_WORDS.test(instruction) && !BUILD_WORDS.test(instruction);
}

/** The prefilled Formation prompt on a folder card. */
export const FORMATION_PROMPT = 'Build an app that shows the key metrics and explain them';

export const MAX_FILE_BYTES = 20 * 1024 * 1024;
export const MAX_BOX_FILES = 20;
export const ACCEPT = '.pdf,.png,.jpg,.jpeg,.webp,.csv,.xlsx,.txt,.md';
/** APP-019: the upload limits, shown before any transfer starts (the server enforces the same). */
export const UPLOAD_LIMITS = `Up to ${MAX_BOX_FILES} files, ${MAX_FILE_BYTES / (1024 * 1024)} MB each: PDF, image, CSV, XLSX or text`;
export const COLUMN_TYPES = ['text', 'integer', 'decimal', 'money', 'date', 'timestamp', 'boolean'] as const;
export type ColumnType = (typeof COLUMN_TYPES)[number];
export type FileKind = 'pdf' | 'image' | 'csv' | 'xlsx' | 'text';
const FILE_KINDS: FileKind[] = ['pdf', 'image', 'csv', 'xlsx', 'text'];

export type Box = {
  box_id: string; number: number; name: string; kind: 'box' | 'uploads' | 'app';
  app_id: string | null; owner: boolean; file_count: number; created_at: string;
};
export type DataInfo = { source_id: string; revision_id: string; normalized_digest: string; row_count: number; fields: { id: string }[] };
export type BoxFile = {
  file_id: string; name: string; kind: FileKind; media_type: string; bytes: number; sha256: string;
  created_at: string; content_url: string; data: DataInfo | null;
};
export type BoxApp = { app_id: string; work_id: string; title: string; kind: 'derived' | 'data'; file_ids: string[]; created_at: string };
export type PreviewColumn = { id: string; header: string; type: ColumnType; nullable: boolean; scale: number | null };
export type Preview = { format: 'csv' | 'xlsx'; sheet: string | null; rows: number; columns: PreviewColumn[]; sample: string[][] };
export type SheetPlacement = { boxId: string; fileId: string; x: number; y: number };
export const sheetPlacementId = (row: Pick<SheetPlacement, 'boxId' | 'fileId'>): string => `${row.boxId}/${row.fileId}`;
/** Saving a newly mounted file must retain references whose authorized
 * metadata is still loading (or temporarily unavailable). Only explicit
 * removal discards a reference. Persist no filenames or cell contents. */
export function mergeSheetPlacements(stored: unknown, mounted: SheetPlacement[], removed: ReadonlySet<string>): SheetPlacement[] {
  const rows = new Map<string, SheetPlacement>();
  for (const row of [...(Array.isArray(stored) ? stored : []), ...mounted]) {
    if (typeof row !== 'object' || row === null) continue;
    const v = row as Record<string, unknown>;
    if (!isUuid(v.boxId) || !isUuid(v.fileId) || !num(v.x) || !num(v.y)) continue;
    const value = { boxId: v.boxId, fileId: v.fileId, x: v.x, y: v.y };
    if (!removed.has(sheetPlacementId(value))) rows.set(sheetPlacementId(value), value);
  }
  return [...rows.values()].slice(-1000); // 50 owned folders × 20 files.
}
export type OriginalPage = {
  format: 'csv' | 'xlsx'; sheets: string[]; sheet_index: number;
  row_count: number; column_count: number; offset: number; page_size: number;
  column_offset: number; column_page_size: number;
  formula_count: number; missing_formula_results: number;
  formula_cells: {row: number; column: number; cached: boolean}[];
  rows: string[][]; sha256: string;
};

/** Reject malformed/truncated pages; original cells are never shortened. */
export function originalPage(value: unknown): OriginalPage | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  const integer = (n: unknown, max: number): n is number => typeof n === 'number' && Number.isInteger(n) && n >= 0 && n <= max;
  if (v.format !== 'csv' && v.format !== 'xlsx') return null;
  if (!Array.isArray(v.sheets) || v.sheets.length > 16 || !v.sheets.every((s) => typeof s === 'string' && s.length <= 8192)) return null;
  if (!integer(v.sheet_index, 15) || (v.format === 'xlsx' && v.sheet_index >= v.sheets.length) || (v.format === 'csv' && (v.sheet_index !== 0 || v.sheets.length !== 0))) return null;
  if (!integer(v.row_count, 1048576) || !integer(v.column_count, 16384) || !integer(v.offset, 1048575) || v.offset % 50 !== 0 || v.page_size !== 50 || (v.offset !== 0 && v.offset >= v.row_count)) return null;
  if (!integer(v.column_offset, 16383) || v.column_offset % 32 !== 0 || v.column_page_size !== 32 || (v.column_offset !== 0 && v.column_offset >= v.column_count)) return null;
  if (!integer(v.formula_count, Math.min(4000000, v.row_count * v.column_count)) || !integer(v.missing_formula_results, v.formula_count)) return null;
  if (typeof v.sha256 !== 'string' || !/^sha256:[0-9a-f]{64}$/.test(v.sha256)) return null;
  if (!Array.isArray(v.rows) || v.rows.length !== Math.min(50, v.row_count - v.offset)) return null;
  const width = Math.min(32, v.column_count - v.column_offset);
  const validCell = (cell: unknown): cell is string => {
    if (typeof cell !== 'string' || cell.length > 131072) return false;
    let count = 0;
    for (const _ of cell) if (++count > 65536) return false;
    return true;
  };
  if (!v.rows.every((row) => Array.isArray(row) && row.length === width && row.every(validCell))) return null;
  if (!Array.isArray(v.formula_cells) || v.formula_cells.length > Math.min(1600, v.formula_count)) return null;
  const seen = new Set<string>();
  let missing = 0;
  for (const cell of v.formula_cells) {
    if (!cell || typeof cell !== 'object' || !integer(cell.row, v.offset + v.rows.length) || cell.row <= v.offset
      || !integer(cell.column, v.column_offset + width) || cell.column <= v.column_offset || typeof cell.cached !== 'boolean') return null;
    const key = `${cell.row}/${cell.column}`;
    if (seen.has(key)) return null;
    seen.add(key);
    if (!cell.cached) {
      if (v.rows[cell.row - v.offset - 1][cell.column - v.column_offset - 1] !== '') return null;
      missing++;
    }
  }
  if (missing > v.missing_formula_results || (v.format === 'csv' && (v.formula_count !== 0 || v.formula_cells.length))) return null;
  return v as OriginalPage;
}

export async function fetchOriginalPage(boxId: string, fileId: string, sheetIndex: number, offset: number, columnOffset = 0): Promise<OriginalPage> {
  const value = await call('POST', `/v1/boxes/${boxId}/files/${fileId}/sheet`, { sheet_index: sheetIndex, offset, column_offset: columnOffset });
  const page = originalPage(value);
  if (!page || page.sheet_index !== sheetIndex || page.offset !== offset || page.column_offset !== columnOffset) throw new BoxError('malformed', 502);
  return page;
}
export type Card = { app_id: string; work_id: string; title: string };
export type Lineage = { box_id: string; box_name: string; files: { file_id: string; name: string; kind: FileKind; source_id: string; revision_id: string; content_url: string }[] };

/** A refusal: the server's code (or a local one) and the status. */
export class BoxError extends Error {
  constructor(
    readonly code: string, readonly status: number, readonly column = '', readonly reason = '',
    /** APP-215: a `daily_limit` the server scoped to the member's own allowance. */
    readonly memberLimit = false,
  ) {
    super(code);
  }
}

const REFUSALS: Record<string, string> = {
  not_found: `That ${noun} or file is not available to you.`,
  file_too_large: 'That file is over 20 MB. Nothing was stored.',
  unsupported_file: 'That file type is not supported here, or its contents do not match its name. Nothing was stored.',
  box_full: `This ${noun} already holds 20 files. Nothing was stored.`,
  too_many_requests: 'Too many uploads in a short time. Try again in a moment.',
  cancelled: 'Upload cancelled. Nothing was stored.',
  cancel_unconfirmed: 'Upload cancelled. If the file still shows up, it finished uploading before the cancel.',
  data_refused: 'Those column types do not fit the file’s values. Nothing was registered.',
  not_a_folder_request: `That did not read as a request about this ${noun}.`,
  could_not_compose: `An app could not be built from this ${noun} right now. Nothing was placed.`,
  data_copy_limit: 'This data exceeds the editable app limit of 100,000 rows or 64 MiB. No app was created. The unchanged original is still available to view or download.',
  data_copy_refused: 'This data could not be copied into an editable app safely. No app was created. The unchanged original is still available to view or download.',
  no_data_files: `This ${noun} has no table (CSV or XLSX) to build from yet. Nothing was placed.`,
  composer_unavailable: 'Building apps is not available on this server right now.',
  [DAILY_LIMIT_CODE]: DAILY_LIMIT_MESSAGE,
  cross_site: 'That request was refused.',
  unavailable: 'The service is unavailable right now. Try again in a moment.',
  network: 'The request could not be sent. Check your connection.',
  malformed: 'That request was not understood.',
};

/** The neutral sentence for a refusal. */
export function refusalText(error: unknown): string {
  if (error instanceof BoxError) {
    if (error.code === 'sheet_unavailable') return fileReadRefusal(error.reason);
    if (error.code === DAILY_LIMIT_CODE) return error.memberLimit ? MEMBER_DAILY_LIMIT_MESSAGE : DAILY_LIMIT_MESSAGE;
    if (error.code === 'data_refused' && error.column) return `Column “${error.column}” does not fit its type. Nothing was registered.`;
    return REFUSALS[error.code] ?? 'That could not be done right now.';
  }
  return REFUSALS.unavailable ?? '';
}

/** Explain admission limits without exposing parser internals or blaming the upload. */
export function fileReadRefusal(reason: string): string {
  if (['input_limit', 'expanded_limit', 'cell_limit', 'row_limit', 'column_limit', 'dimension_limit', 'sheet_limit', 'shared_string_limit', 'text_limit', 'output_limit', 'entry_limit'].includes(reason)) {
    return 'This file exceeds a viewing limit: 20 MB uploaded, 100 MB unpacked, 4 million cells, 16 sheets, or 64K characters per cell. A page must fit within 8 MB. The original is still available to download.';
  }
  if (['parse_deadline', 'parse_resource_limit', 'fuel_exhausted', 'memory_limit'].includes(reason)) return 'Reading this file exceeded the processing budget. Try a smaller sheet or split the file. The original is still available to download.';
  // APP-215: both parser slots were busy for the whole wait; the file is stored and can be read again.
  if (reason === 'parse_busy') return 'Other files are being read right now. Try again in a moment; the file is stored and the original is available to download.';
  if (reason.includes('macro')) return 'Macro-enabled workbooks cannot be viewed here. Save a copy as an ordinary XLSX file; the original remains available to download.';
  if (reason.includes('external_link')) return 'This workbook links to external content. Save a self-contained copy to view it here; the original remains available to download.';
  if (reason === 'csv_utf8_required') return 'This CSV uses an unsupported text encoding. Export it as UTF-8 CSV to view it here; the original remains available to download.';
  if (reason === 'archive_method_or_encryption') return 'This workbook is encrypted or uses unsupported ZIP compression. Save an unencrypted XLSX copy to view it here; the original remains available to download.';
  return 'This file could not be displayed safely. No substitute data is shown. You can download the unchanged original.';
}

const str = (value: unknown): value is string => typeof value === 'string';
const num = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value);

export function box(value: unknown): Box | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (!isUuid(v.box_id) || !num(v.number) || !str(v.name) || !['box', 'uploads', 'app'].includes(v.kind as string)) return null;
  return {
    box_id: v.box_id, number: v.number, name: v.name.slice(0, 120), kind: v.kind as Box['kind'],
    app_id: isUuid(v.app_id) ? v.app_id : null, owner: v.owner === true,
    file_count: num(v.file_count) ? v.file_count : 0, created_at: str(v.created_at) ? v.created_at : '',
  };
}

function dataInfo(value: unknown): DataInfo | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (!isUuid(v.source_id) || !isUuid(v.revision_id) || !num(v.row_count)) return null;
  const fields = Array.isArray(v.fields)
    ? v.fields.flatMap((f) => (typeof f === 'object' && f !== null && str((f as Record<string, unknown>).id) ? [{ id: (f as Record<string, string>).id }] : []))
    : [];
  return { source_id: v.source_id, revision_id: v.revision_id, normalized_digest: str(v.normalized_digest) ? v.normalized_digest : '', row_count: v.row_count, fields };
}

/** The content route of a file, rebuilt from checked ids (never a server string). */
export function contentUrl(boxId: string, fileId: string): string {
  return `/v1/boxes/${boxId}/files/${fileId}/content`;
}

export function boxFile(value: unknown, boxId: string): BoxFile | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (!isUuid(v.file_id) || !str(v.name) || !FILE_KINDS.includes(v.kind as FileKind)) return null;
  return {
    file_id: v.file_id, name: v.name.slice(0, 200), kind: v.kind as FileKind,
    media_type: str(v.media_type) ? v.media_type : '', bytes: num(v.bytes) ? v.bytes : 0,
    sha256: str(v.sha256) ? v.sha256 : '', created_at: str(v.created_at) ? v.created_at : '',
    content_url: contentUrl(boxId, v.file_id), data: dataInfo(v.data),
  };
}

function boxApp(value: unknown): BoxApp | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (!isUuid(v.app_id) || !isUuid(v.work_id) || !str(v.title)) return null;
  return {
    app_id: v.app_id, work_id: v.work_id, title: v.title.slice(0, 200), kind: v.kind === 'data' ? 'data' : 'derived',
    file_ids: Array.isArray(v.file_ids) ? v.file_ids.filter(isUuid) : [], created_at: str(v.created_at) ? v.created_at : '',
  };
}

export function preview(value: unknown): Preview | { refused: string } | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (str(v.refused)) return { refused: v.refused };
  if ((v.format !== 'csv' && v.format !== 'xlsx') || !Array.isArray(v.columns)) return null;
  const columns: PreviewColumn[] = [];
  for (const c of v.columns.slice(0, 32)) {
    if (typeof c !== 'object' || c === null) return null;
    const col = c as Record<string, unknown>;
    if (!str(col.id) || !/^[a-z][a-z0-9_]{0,63}$/.test(col.id) || !COLUMN_TYPES.includes(col.type as ColumnType)) return null;
    columns.push({
      id: col.id, header: str(col.header) ? col.header.slice(0, 120) : col.id, type: col.type as ColumnType,
      nullable: col.nullable === true, scale: num(col.scale) ? col.scale : null,
    });
  }
  const sample = Array.isArray(v.sample)
    ? v.sample.slice(0, 20).map((row) => (Array.isArray(row) ? row.slice(0, 32).map((cell) => (str(cell) ? cell.slice(0, 200) : '')) : []))
    : [];
  return { format: v.format, sheet: str(v.sheet) ? v.sheet : null, rows: num(v.rows) ? v.rows : 0, columns, sample };
}

function card(value: unknown): Card | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  return isUuid(v.app_id) && isUuid(v.work_id) ? { app_id: v.app_id, work_id: v.work_id, title: str(v.title) ? v.title : 'Data' } : null;
}

export async function call(method: string, url: string, body?: unknown, key?: string): Promise<Record<string, unknown>> {
  let response: Response;
  try {
    response = await fetch(url, {
      method,
      credentials: 'same-origin',
      cache: 'no-store',
      ...(body === undefined ? {} : {
        headers: { 'content-type': 'application/json', ...(key ? { 'idempotency-key': key } : {}) },
        body: JSON.stringify(body),
      }),
    });
  } catch {
    throw new BoxError('network', 0);
  }
  const json = (await response.json().catch(() => null)) as Record<string, unknown> | null;
  if (!response.ok) {
    throw new BoxError(str(json?.code) ? json.code : 'unavailable', response.status, str(json?.column) ? json.column : '', str(json?.reason) ? json.reason : '', json?.scope === 'member');
  }
  if (!json) throw new BoxError('unavailable', response.status);
  return json;
}

export async function listBoxes(): Promise<Box[]> {
  const json = await call('GET', '/v1/boxes');
  return Array.isArray(json.boxes) ? json.boxes.map(box).filter((b): b is Box => b !== null) : [];
}

export async function createBox(name: string, appId?: string): Promise<Box> {
  const json = await call('POST', '/v1/boxes', appId ? { name, app_id: appId } : { name });
  const made = box(json.box);
  if (!made) throw new BoxError('unavailable', 500);
  return made;
}

/** Renames a folder the member owns. */
export async function renameBox(boxId: string, name: string): Promise<Box> {
  if (!isUuid(boxId)) throw new BoxError('not_found', 404);
  const json = await call('POST', `/v1/boxes/${boxId}/name`, { name });
  const made = box(json.box);
  if (!made) throw new BoxError('unavailable', 500);
  return made;
}

export async function uploadsBox(): Promise<Box> {
  const json = await call('POST', '/v1/boxes/uploads', {});
  const made = box(json.box);
  if (!made) throw new BoxError('unavailable', 500);
  return made;
}

export type BoxContents = { box: Box; files: BoxFile[]; apps: BoxApp[] };
export async function getBox(boxId: string): Promise<BoxContents> {
  if (!isUuid(boxId)) throw new BoxError('not_found', 404);
  const json = await call('GET', `/v1/boxes/${boxId}`);
  const found = box(json.box);
  if (!found) throw new BoxError('unavailable', 500);
  return {
    box: found,
    files: Array.isArray(json.files) ? json.files.map((f) => boxFile(f, boxId)).filter((f): f is BoxFile => f !== null) : [],
    apps: Array.isArray(json.apps) ? json.apps.map(boxApp).filter((a): a is BoxApp => a !== null) : [],
  };
}

export type Uploaded = { file: BoxFile; preview: Preview | { refused: string } | null };
/**
 * APP-019: `signal` cancels the transfer. The server reads the whole body
 * before it stores anything, so a transfer cut off early stores nothing: a
 * `cancelled` refusal. Progress is reported in steps, so a cancel after the
 * last step showed 90% or more, or before any step, may have crossed the
 * end of the transfer: a `cancel_unconfirmed` refusal, and the caller checks
 * or says the file may be there. `sent` runs once the whole file has left
 * the browser (progress at 100%, or the end of the upload, whichever comes
 * first; some browsers end the upload only when the answer starts): from
 * then on the server may already be storing it, so callers stop offering
 * Cancel.
 */
export type UploadOptions = { signal?: AbortSignal; sent?: () => void };
/** APP-019: a refusal that is the member's own cancel (certain or not). */
export function isCancel(error: unknown): error is BoxError {
  return error instanceof BoxError && (error.code === 'cancelled' || error.code === 'cancel_unconfirmed');
}
/** One file, one multipart part named `file`, with progress (0..1). */
export function uploadFile(boxId: string, file: File, progress: (fraction: number) => void, options: UploadOptions = {}): Promise<Uploaded> {
  return new Promise((resolve, reject) => {
    if (!isUuid(boxId)) {
      reject(new BoxError('not_found', 404));
      return;
    }
    const { signal, sent } = options;
    if (signal?.aborted) {
      reject(new BoxError('cancelled', 0));
      return;
    }
    const form = new FormData();
    form.append('file', file, file.name);
    const xhr = new XMLHttpRequest();
    xhr.open('POST', `/v1/boxes/${boxId}/files`);
    xhr.responseType = 'text';
    let settled = false;
    let gone = false;
    let reached: number | null = null;
    const cancel = () => xhr.abort();
    const done = () => { settled = true; signal?.removeEventListener('abort', cancel); };
    const leave = () => {
      if (settled || gone) return;
      gone = true;
      sent?.();
    };
    signal?.addEventListener('abort', cancel, { once: true });
    xhr.upload.addEventListener('progress', (event) => {
      if (!event.lengthComputable) return;
      reached = event.loaded / event.total;
      progress(reached);
      if (event.loaded >= event.total) leave();
    });
    xhr.upload.addEventListener('load', leave);
    xhr.addEventListener('abort', () => {
      if (settled) return;
      done();
      const early = !gone && reached !== null && reached < 0.9;
      reject(new BoxError(early ? 'cancelled' : 'cancel_unconfirmed', 0));
    });
    xhr.addEventListener('error', () => {
      if (settled) return;
      done();
      reject(new BoxError('network', 0));
    });
    xhr.addEventListener('load', () => {
      if (settled) return;
      done();
      let json: Record<string, unknown> | null = null;
      try {
        json = JSON.parse(xhr.responseText) as Record<string, unknown>;
      } catch {
        json = null;
      }
      if (xhr.status < 200 || xhr.status >= 300) {
        reject(new BoxError(str(json?.code) ? json.code : 'unavailable', xhr.status));
        return;
      }
      const made = boxFile(json?.file, boxId);
      if (!made) {
        reject(new BoxError('unavailable', xhr.status));
        return;
      }
      progress(1);
      resolve({ file: made, preview: preview(json?.preview) });
    });
    xhr.send(form);
  });
}

export async function fetchPreview(boxId: string, fileId: string): Promise<Preview | { refused: string } | null> {
  if (!isUuid(boxId) || !isUuid(fileId)) throw new BoxError('not_found', 404);
  return preview(await call('GET', `/v1/boxes/${boxId}/files/${fileId}/preview`));
}

export type ConfirmedColumn = { id: string; type: ColumnType; nullable: boolean; scale?: number };
export async function makeData(boxId: string, fileId: string, columns: ConfirmedColumn[], asCard: boolean): Promise<{ data: DataInfo | null; card: Card | null }> {
  if (!isUuid(boxId) || !isUuid(fileId)) throw new BoxError('not_found', 404);
  const json = await call('POST', `/v1/boxes/${boxId}/files/${fileId}/data`, { columns, card: asCard });
  return { data: dataInfo(json.data), card: card(json.card) };
}

/**
 * ADR-011 I4 (APP-124 review): a key for one confirm of Make a card or ✨ Make an app, 128 random bits as
 * 32 lowercase hex digits; the confirm reuses it on retry, so the server answers the first result.
 */
export function idempotencyKey(): string {
  const random = new Uint8Array(16);
  crypto.getRandomValues(random);
  return Array.from(random, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

export async function makeApp(boxId: string, purpose: string, fileIds?: string[], key?: string): Promise<{ app_id: string; work_id: string; title: string; files: number; timings: unknown }> {
  if (!isUuid(boxId)) throw new BoxError('not_found', 404);
  const json = await call('POST', `/v1/boxes/${boxId}/apps`, fileIds ? { purpose, file_ids: fileIds.filter(isUuid) } : { purpose }, key);
  if (!isUuid(json.app_id) || !isUuid(json.work_id)) throw new BoxError('unavailable', 500);
  return { app_id: json.app_id, work_id: json.work_id, title: str(json.title) ? json.title : 'Generated app', files: num(json.files) ? json.files : 0, timings: json.timings };
}

/**
 * APP-124 **Make a card**: formation constrained to one card. The server
 * makes a minimal app named after the folder (or the file) with exactly one
 * card, the most useful view of its data, linked back to the folder, and
 * names it (`address`, the app's `/name`) when a name is free.
 */
export async function makeCard(boxId: string, key?: string, fileIds?: string[]): Promise<{ app_id: string; work_id: string; title: string; address: string | null; timings: unknown }> {
  if (!isUuid(boxId)) throw new BoxError('not_found', 404);
  const ids = fileIds?.filter(isUuid).slice(0, 20);
  const json = await call('POST', `/v1/boxes/${boxId}/apps`, ids?.length ? { one_card: true, file_ids: ids } : { one_card: true }, key);
  if (!isUuid(json.app_id) || !isUuid(json.work_id)) throw new BoxError('unavailable', 500);
  const address = str(json.address) && /^[a-z][a-z0-9-]{1,31}$/.test(json.address) ? json.address : null;
  return { app_id: json.app_id, work_id: json.work_id, title: str(json.title) ? json.title.slice(0, 120) : 'Card', address, timings: json.timings };
}

/** APP-124: a row an answer about a folder used: the file (and its SHA-256), the sheet, the n-th row under the header. */
export type RowReference = { ref: string; file_id: string; file: string; sha256: string; sheet: string | null; row: number; label: string };

/** APP-124: one answer about a folder's tables, exactly `{text, references}`; null when the shape is anything else. */
export function folderAnswer(value: unknown): { text: string; references: RowReference[] } | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (Object.keys(v).some((key) => key !== 'text' && key !== 'references') || !str(v.text) || !Array.isArray(v.references)) return null;
  const references = v.references.flatMap((item): RowReference[] => {
    if (typeof item !== 'object' || item === null) return [];
    const r = item as Record<string, unknown>;
    if (!str(r.ref) || !isUuid(r.file_id) || !str(r.file) || !num(r.row) || r.row < 1) return [];
    return [{
      ref: r.ref, file_id: r.file_id, file: r.file.slice(0, 200), sha256: str(r.sha256) ? r.sha256 : '',
      sheet: str(r.sheet) ? r.sheet.slice(0, 120) : null, row: Math.floor(r.row), label: str(r.label) ? r.label.slice(0, 200) : '',
    }];
  });
  return { text: v.text, references };
}

export async function attachFile(boxId: string, fileId: string, appId: string, workId: string): Promise<{ box: Box | null; card: Card | null }> {
  if (![boxId, fileId, appId, workId].every(isUuid)) throw new BoxError('not_found', 404);
  const json = await call('POST', `/v1/boxes/${boxId}/files/${fileId}/attach`, { app_id: appId, work_id: workId });
  return { box: box(json.box), card: card(json.card) };
}

const lineageCache = new Map<string, Promise<Lineage | null>>();
/** The box a work was built from (cached per page; null: none or not readable). */
export function lineage(appId: string, workId: string): Promise<Lineage | null> {
  if (!isUuid(appId) || !isUuid(workId)) return Promise.resolve(null);
  const key = `${appId}/${workId}`;
  let found = lineageCache.get(key);
  if (!found) {
    found = call('GET', `/v1/boxes/lineage/${appId}/${workId}`).then((json) => {
      if (!isUuid(json.box_id)) return null;
      const boxId = json.box_id;
      const files = Array.isArray(json.files) ? json.files.flatMap((value) => {
        if (typeof value !== 'object' || value === null) return [];
        const f = value as Record<string, unknown>;
        if (!isUuid(f.file_id) || !str(f.name)) return [];
        return [{
          file_id: f.file_id, name: f.name.slice(0, 200), kind: (FILE_KINDS.includes(f.kind as FileKind) ? f.kind : 'csv') as FileKind,
          source_id: isUuid(f.source_id) ? f.source_id : '', revision_id: isUuid(f.revision_id) ? f.revision_id : '',
          content_url: contentUrl(boxId, f.file_id),
        }];
      }) : [];
      return { box_id: boxId, box_name: str(json.box_name) ? json.box_name.slice(0, 120) : 'Box', files };
    }).catch(() => null).then((result) => {
      // APP-113: only a found lineage is kept; a miss or a failure asks again next time.
      if (!result) lineageCache.delete(key);
      return result;
    });
    lineageCache.set(key, found);
  }
  return found;
}

/** "12.4 KB": the canvas's one byte format, steps of 1000 (`display.ts` `amount`, as the server's `canvas_display`). */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '';
  return amount(true, false, BigInt(Math.floor(bytes)))[0];
}

/** Whether a local file is tabular data (by name; the server judges the bytes). */
export function isDataFile(file: File): boolean {
  return /\.(csv|xlsx)$/i.test(file.name);
}

/** The preview's columns as the confirmation the server expects (the defaults). */
export function defaultColumns(p: Preview): ConfirmedColumn[] {
  return p.columns.map((c) => ({ id: c.id, type: c.type, nullable: c.nullable, ...(c.scale !== null ? { scale: c.scale } : {}) }));
}

// --- The Brief (AI brief, cited from the folder's files) ---

export type CitePart = { text: string; cite: { file_id: string; name: string; page: number | null } };
export type ValuePart = { value: string; exact: string; view_id: string; view_title: string; receipt_digest: string; app_id: string; work_id: string };
export type BriefPart = { text: string } | CitePart | ValuePart;
export type BriefFile = { file_id: string; name: string; kind: FileKind; status: 'included' | 'too_large' | 'names_only'; paragraph: BriefPart[] };
export type Brief = { state: 'ready' | 'none'; label: string; generated_at: string | null; overview: BriefPart[]; files: BriefFile[]; key_points: BriefPart[][] };

function briefPart(value: unknown): BriefPart | null {
  if (typeof value !== 'object' || value === null) return null;
  const p = value as Record<string, unknown>;
  if (str(p.value) && str(p.view_id) && /^[a-z][a-z0-9_]{0,63}$/.test(p.view_id)) {
    return {
      value: p.value.slice(0, 80), exact: str(p.exact) ? p.exact.slice(0, 80) : '', view_id: p.view_id,
      view_title: str(p.view_title) ? p.view_title.slice(0, 120) : p.view_id, receipt_digest: str(p.receipt_digest) ? p.receipt_digest.slice(0, 80) : '',
      app_id: isUuid(p.app_id) ? p.app_id : '', work_id: isUuid(p.work_id) ? p.work_id : '',
    };
  }
  if (!str(p.text)) return null;
  const cite = p.cite as Record<string, unknown> | undefined;
  if (cite && typeof cite === 'object' && isUuid(cite.file_id)) {
    return {
      text: p.text.slice(0, 800),
      cite: { file_id: cite.file_id, name: str(cite.name) ? cite.name.slice(0, 200) : 'file', page: num(cite.page) && cite.page >= 1 ? Math.floor(cite.page) : null },
    };
  }
  return { text: p.text.slice(0, 800) };
}
const parts = (value: unknown, max = 40): BriefPart[] =>
  Array.isArray(value) ? value.slice(0, max).map(briefPart).filter((p): p is BriefPart => p !== null) : [];

function briefOf(value: unknown): Brief | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  if (v.state !== 'ready' && v.state !== 'none') return null;
  const files = Array.isArray(v.files) ? v.files.slice(0, 20).flatMap((value_): BriefFile[] => {
    if (typeof value_ !== 'object' || value_ === null) return [];
    const f = value_ as Record<string, unknown>;
    if (!isUuid(f.file_id) || !str(f.name)) return [];
    const status = f.status === 'too_large' || f.status === 'names_only' ? f.status : 'included';
    return [{ file_id: f.file_id, name: f.name.slice(0, 200), kind: FILE_KINDS.includes(f.kind as FileKind) ? f.kind as FileKind : 'text', status, paragraph: parts(f.paragraph) }];
  }) : [];
  return {
    state: v.state, label: str(v.label) ? v.label.slice(0, 80) : 'AI brief · cited from your files',
    generated_at: str(v.generated_at) ? v.generated_at : null, overview: parts(v.overview), files,
    key_points: Array.isArray(v.key_points) ? v.key_points.slice(0, 12).map((point) => parts(point)).filter((point) => point.length > 0) : [],
  };
}

/** `GET` the folder's brief, or `POST` to (re)generate it. */
export async function brief(boxId: string, generate: boolean): Promise<Brief> {
  if (!isUuid(boxId)) throw new BoxError('not_found', 404);
  const json = await call(generate ? 'POST' : 'GET', `/v1/boxes/${boxId}/brief`, generate ? {} : undefined);
  const found = briefOf(json);
  if (!found) throw new BoxError('unavailable', 500);
  return found;
}
