import { renderRecordComponents } from '../record-components/render';
import type { WireRecordComponent } from '../record-components/types';
import type { PresentationProps } from '../presentation/presentation';
// APP-144: trusted presentation props become a closed DOM vocabulary. The
// JSON comes from the same authorized native document route; no HTML is parsed.
type Cell = { text: string; raw: string };
type Pair = { label: string; value: string; raw: string };
type View = {
  id: string; title: string; state: string; badge: string; message: string;
  has_summary: boolean; summary: Pair[]; has_table: boolean;
  columns: Cell[]; rows: { cells: Cell[] }[];
  has_chart?: boolean; chart?: {
    label: string; caption: string; view_box: string; has_bars: boolean; has_line: boolean; line: string; area: string;
    bars: { x: string; y: string; width: string; height: string; tip: string }[];
    grid: { y: string; label_y: string; text: string }[]; ticks: { x: string; anchor: string; text: string }[];
  };
  has_receipt: boolean; receipt_digest: string; receipt: Pair[]; receipt_json: string;
};
type Field = {
  input_mode: string;
  label: string; input: string; value: string; spec: string; spec_input: string;
  writable: boolean; read_only: boolean; has_text: boolean; has_choices: boolean;
  choices: { value: string; label?: string; selected?: boolean }[];
  /** APP-205: a reference with nothing to choose (a disabled select). */
  no_choices?: boolean;
  /** ADR-020 §9 (APP-208): a multi-select, one checkbox per declared value, the held ones checked. */
  has_checkboxes?: boolean;
};
type Form = {
  id?: string; title: string; collection: string; command: string; action: string; csrf: string;
  idempotency_key: string; publication: string; schema: string; schema_version: string;
  record: string; record_version: string; work_version: string; fields: Field[]; submit: string;
};
type Records = {
  title: string; summary: string; collection: string; has_no_rows: boolean; has_rows: boolean;
  columns: Cell[];
  rows: { record_id?: string; version: string; committed_at: string; commit_sequence: string; cells: Cell[] }[];
};
export type DocumentProps = {
  presentation?: PresentationProps; title?: string; app: string; work: string; action: string; forms: Form[]; record_cards: Records[];
  records_truncated: boolean; views: View[]; parts?: Part[]; csrf?: string;
};

type Part = {
  id: string; title: string; kind: string; class: string; text: string; collection: string;
  is_note: boolean; is_form: boolean; has_selector: boolean; selection_name: string; selected: string;
  choices: { id: string; label: string; selected: boolean }[];
  message: string; forms: Form[]; views: View[]; record_components?: WireRecordComponent[];
};

function element<K extends keyof HTMLElementTagNameMap>(
  document: Document, tag: K, attributes: Record<string, string> = {}, ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  node.append(...children);
  return node;
}

function input(document: Document, name: string, value: string, type = 'hidden'): HTMLInputElement {
  return element(document, 'input', { type, name, value });
}

function formSection(document: Document, props: DocumentProps, form: Form): HTMLElement {
  const expectedAction = `/v1/work/${props.app}/${props.work}/commands/${form.command}`;
  if (!/^[a-z][a-z0-9_]{0,63}$/.test(form.command) || form.action !== expectedAction) throw new Error('invalid command action');
  const section = element(document, 'section', {
    class: 'view document-form', 'data-document-form': form.id || form.collection, 'aria-label': form.title,
  }, element(document, 'h2', {}, form.title));
  const node = element(document, 'form', { method: 'post', action: form.action, 'data-command': form.command });
  const hidden: Record<string, string> = {
    csrf: form.csrf, idempotency_key: form.idempotency_key, collection_id: form.collection,
    publication_id: form.publication, schema_id: form.schema, schema_version_expected: form.schema_version,
    record_id: form.record, expected_record_version: form.record_version, expected_work_version: form.work_version,
  };
  for (const [name, value] of Object.entries(hidden)) node.append(input(document, name, value));
  for (const field of form.fields) {
    const label = element(document, 'label', { class: 'document-field' }, element(document, 'span', {}, field.label));
    if (field.has_text) { const control = input(document, field.input, field.value, 'text'); control.setAttribute('inputmode', field.input_mode || 'text'); label.append(control); }
    if (field.has_choices) {
      const select = element(document, 'select', { name: field.input });
      for (const choice of field.choices) select.append(element(document, 'option', { value: choice.value }, choice.label ?? choice.value));
      // Match the native form: an empty new field uses the first offered
      // choice; a declared existing value selects its exact choice; a
      // reference picker (APP-205) selects the choice the server marked.
      const marked = field.choices.find(choice => choice.selected);
      if (field.choices.some(choice => choice.value === field.value)) select.value = field.value;
      else if (marked) select.value = marked.value;
      label.append(select);
    }
    if (field.no_choices) {
      label.append(element(document, 'select', { name: field.input, disabled: '' }, element(document, 'option', { value: '' }, 'Nothing to choose yet')));
    }
    if (field.has_checkboxes) {
      // ADR-020 §9 (APP-208): one checkbox per declared value, in declaration
      // order, the held ones checked, under the field's one input name after
      // an empty hidden sentinel (so "nothing checked" posts as null).
      const group = element(document, 'span', { class: 'document-choices', role: 'group' }, input(document, field.input, ''));
      for (const choice of field.choices) {
        const box = element(document, 'input', { type: 'checkbox', name: field.input, value: choice.value }) as HTMLInputElement;
        if (choice.selected) { box.setAttribute('checked', ''); box.checked = true; }
        group.append(element(document, 'label', { class: 'document-choice' }, box, ` ${choice.label ?? choice.value}`));
      }
      label.append(group);
    }
    if (field.read_only) label.append(element(document, 'span', {}, field.value));
    if (field.writable) label.append(input(document, field.spec_input, field.spec));
    node.append(label);
  }
  node.append(element(document, 'button', { type: 'submit' }, form.submit),
    element(document, 'p', { role: 'status', 'data-command-status': '' }));
  section.append(node);
  return section;
}

function heading(document: Document, columns: Cell[], record = false): HTMLTableSectionElement {
  const row = element(document, 'tr');
  for (const column of columns) row.append(element(document, 'th', { scope: 'col' }, column.text));
  if (record) row.append(element(document, 'th', { scope: 'col' }, 'Record'));
  return element(document, 'thead', {}, row);
}

function recordSection(document: Document, props: DocumentProps | null, card: Records): HTMLElement {
  const section = element(document, 'section', {
    class: 'view document-records', 'data-collection': card.collection, 'aria-label': card.title,
  }, element(document, 'h2', {}, card.title), element(document, 'p', {}, card.summary));
  if (card.has_no_rows) section.append(element(document, 'p', {}, 'No records yet.'));
  if (card.has_rows) {
    const body = element(document, 'tbody');
    for (const row of card.rows) {
      const tr = element(document, 'tr');
      for (const cell of row.cells) tr.append(element(document, 'td', {}, cell.text));
      const provenance = element(document, 'td');
      if (props && row.record_id) {
        const path = `/work/${encodeURIComponent(props.app)}/${encodeURIComponent(props.work)}/records/${encodeURIComponent(card.collection)}/${encodeURIComponent(row.record_id)}`;
        provenance.append(element(document, 'a', { href: path }, 'Open record'));
      }
      provenance.append(element(document, 'small', {}, `Revision ${row.version} · ${row.committed_at} · Commit ${row.commit_sequence}`));
      tr.append(provenance);
      body.append(tr);
    }
    section.append(element(document, 'table', {}, heading(document, card.columns, true), body));
  }
  return section;
}

export type ReadOnlyPart = Pick<Part, 'id' | 'title' | 'class' | 'text' | 'is_note' | 'is_form' | 'message' | 'views' | 'record_components'>;
export type ReadOnlyProps = Pick<DocumentProps, 'presentation' | 'record_cards' | 'records_truncated' | 'views'> & { parts?: ReadOnlyPart[] };
/** Shared recipients receive no ordinary record links, form controls or write actions. */
export function renderReadOnlyRegions(document: Document, props: ReadOnlyProps): HTMLElement {
  const root = element(document, 'div', { class: 'shared-parts', 'data-shared-parts': '' });
  const views = element(document, 'div', { class: 'document-parts', 'data-document-parts': '' });
  if (props.parts) for (const part of props.parts) {
    const section = element(document, 'article', { class: layoutClass(part), 'data-document-part': part.id, 'data-component': part.id });
    if (part.is_note) section.append(element(document, 'section', { class: 'view document-note' }, element(document, 'h2', {}, part.title), element(document, 'p', {}, part.text)));
    if (part.is_form) section.append(element(document, 'section', { class: 'view' }, element(document, 'h2', {}, part.title), element(document, 'p', { class: 'document-form-message' }, part.message)));
    if (part.record_components?.length) section.append(renderRecordComponents(part.record_components, document));
    for (const card of part.views) section.append(viewSection(document, card));
    views.append(section);
  } else for (const card of props.views) views.append(viewSection(document, card));
  const records = element(document, 'div', { 'data-document-records': '' });
  for (const card of props.record_cards) records.append(recordSection(document, null, card));
  if (props.records_truncated) records.append(element(document, 'p', { class: 'notice' }, 'Showing the newest records. This listing has reached its limit.'));
  root.append(views, records);
  return root;
}

function chartFigure(document: Document, chart: NonNullable<View['chart']>): HTMLElement {
  const svg = (tag: string, attrs: Record<string, string>, text = '') => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
    if (text) node.textContent = text;
    return node;
  };
  const root = svg('svg', { class: 'document-chart-svg', viewBox: chart.view_box, role: 'img', 'aria-label': chart.label });
  for (const line of chart.grid) root.append(svg('line', { class: 'document-grid', x1: '52', x2: '552', y1: line.y, y2: line.y }), svg('text', { class: 'document-axis', x: '44', y: line.label_y, 'text-anchor': 'end' }, line.text));
  for (const tick of chart.ticks) root.append(svg('text', { class: 'document-axis', x: tick.x, y: '180', 'text-anchor': tick.anchor }, tick.text));
  if (chart.has_bars) for (const bar of chart.bars) {
    const node = svg('rect', { class: 'cv-bar', x: bar.x, y: bar.y, width: bar.width, height: bar.height, rx: '2' });
    node.append(svg('title', {}, bar.tip)); root.append(node);
  }
  if (chart.has_line) root.append(svg('path', { class: 'document-area', d: chart.area }), svg('path', { class: 'document-line', d: chart.line }));
  return element(document, 'figure', { class: 'document-chart' }, root, element(document, 'figcaption', {}, chart.caption));
}

function viewSection(document: Document, card: View): HTMLElement {
  const section = element(document, 'section', {
    class: 'view', 'data-view': card.id, 'data-state': card.state, 'aria-label': card.title,
  }, element(document, 'h2', {}, card.title), element(document, 'p', { class: 'state', role: 'status' },
    element(document, 'span', { class: 'badge' }, card.badge), ' ', card.message));
  // Only a released ready result may carry values. Empty results can carry
  // their real receipt, and no failed/denied state can manufacture a number.
  if (card.state === 'ready' && card.has_summary) {
    const list = element(document, 'dl', { class: 'summary' });
    for (const item of card.summary) list.append(element(document, 'div', {},
      element(document, 'dt', {}, item.label), element(document, 'dd', { class: 'value', title: item.raw }, item.value)));
    section.append(list);
  }
  if (card.state === 'ready' && card.has_chart && card.chart) section.append(chartFigure(document, card.chart));
  if (card.state === 'ready' && card.has_table) {
    const body = element(document, 'tbody');
    for (const row of card.rows) {
      const tr = element(document, 'tr');
      for (const cell of row.cells) tr.append(element(document, 'td', { class: 'value', title: cell.raw }, cell.text));
      body.append(tr);
    }
    section.append(element(document, 'table', {}, heading(document, card.columns), body));
  }
  if ((card.state === 'ready' || card.state === 'empty') && card.has_receipt) {
    const list = element(document, 'dl');
    for (const item of card.receipt) list.append(element(document, 'div', {},
      element(document, 'dt', {}, item.label), element(document, 'dd', {}, element(document, 'code', {}, item.value))));
    // APP-090: the receipt starts expanded, as on the server-rendered page.
    section.append(element(document, 'details', { class: 'receipt', open: '' },
      element(document, 'summary', {}, 'Receipt ', element(document, 'code', {}, card.receipt_digest)),
      list, element(document, 'pre', {}, card.receipt_json)));
  }
  return section;
}

/** Every layout token belongs to the renderer's finite vocabulary. */
function layoutClass(part: { class: string }): string {
  if (!/^document-part document-column-(?:[0-9]|1[01]) document-width-(?:[1-9]|1[0-2]) document-row-(?:[1-9]|1[0-9]|2[0-4])$/.test(part.class)) throw new Error('invalid layout');
  return part.class;
}

function partSection(document: Document, props: DocumentProps, part: Part): HTMLElement {
  const section = element(document, 'article', { id: `part-${part.id}`, class: layoutClass(part),
    'data-document-part': part.id, 'data-component': part.id, 'data-view': part.id, 'data-kind': part.kind, 'data-collection': part.collection });
  if (part.is_note) section.append(element(document, 'section', { class: 'view document-note' },
    element(document, 'h2', {}, part.title), element(document, 'p', {}, part.text)));
  if (part.has_selector) {
    if (part.selection_name !== `selection.${part.id}`) throw new Error('invalid selection');
    const form = element(document, 'form', { method: 'post', action: props.action, class: 'document-selection', 'data-document-selection': '' });
    const select = element(document, 'select', { name: part.selection_name });
    for (const choice of part.choices) select.append(element(document, 'option', { value: choice.id }, choice.label));
    select.value = part.selected;
    form.append(input(document, 'csrf', props.csrf || ''), input(document, 'document_action', 'refresh'),
      element(document, 'label', {}, element(document, 'span', {}, `${part.title}: choose a record`), select),
      element(document, 'button', { type: 'submit' }, 'Open record in this form'));
    section.append(form);
  }
  if (part.is_form && part.message) section.append(element(document, 'p', { class: 'document-form-message' }, part.message));
  if (part.record_components?.length) section.append(renderRecordComponents(part.record_components, document));
  for (const form of part.forms) section.append(formSection(document, props, form));
  for (const view of part.views) section.append(viewSection(document, view));
  section.append(element(document, 'button', { type: 'button', class: 'document-ask-part', 'data-ask-card': '' }, 'Ask about this part'));
  return section;
}

/** The caller validates exact work identity before replacing these regions. */
export function renderRegions(document: Document, props: DocumentProps): {
  records: HTMLElement; views: HTMLElement; forms: HTMLElement; parts: HTMLElement;
} {
  const records = element(document, 'div', { 'data-document-records': '' });
  for (const card of props.record_cards) records.append(recordSection(document, props, card));
  if (props.records_truncated) records.append(element(document, 'p', { class: 'notice' },
    'Showing the newest records. This listing has reached its limit.'));
  const views = element(document, 'div', { 'data-document-views': '' });
  for (const card of props.views) views.append(viewSection(document, card));
  const forms = element(document, 'div', { class: 'document-forms', 'data-document-forms': '' });
  for (const form of props.forms) forms.append(formSection(document, props, form));
  const parts = element(document, 'div', { class: 'document-parts', 'data-document-parts': '' });
  for (const part of props.parts || []) parts.append(partSection(document, props, part));
  return { records, views, forms, parts };
}
