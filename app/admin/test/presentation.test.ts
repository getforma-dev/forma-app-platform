import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { applyPresentationTheme, parsePresentation, presentationFor, invalidatePresentation, hiddenAppComponents, saveHiddenAppComponents, appComponentVisible } from '../src/presentation/presentation.ts';
// Move-aware DOM spy, with no HTML parser or executable markup sink.
class N {
  parentElement: E | null = null;
  constructor(readonly ownerDocument: D) {}
  get isConnected(): boolean { return !!this.parentElement?.isConnected; }
  remove() { const p = this.parentElement; if (p) p.children = p.children.filter(n => n !== this); this.parentElement = null; }
  replaceWith(n: N) { const p = this.parentElement; if (!p) return; const i = p.children.indexOf(this); n.remove(); p.children.splice(i, 1, n); n.parentElement = p; this.parentElement = null; }
}
class E extends N {
  children: N[] = []; dataset: Record<string,string> = {}; attributes: Record<string,string> = {};
  textContent = ''; className = ''; hidden = false; open = false; disabled = false; type = ''; value = ''; tabIndex = 0;
  listeners = new Map<string, ((e: any) => void)[]>();
  classList = { add: (...names: string[]) => { this.className += ` ${names.join(' ')}`; } };
  constructor(doc: D, readonly tag: string) { super(doc); }
  override get isConnected(): boolean { return this === this.ownerDocument.root || super.isConnected; }
  get childElementCount() { return this.children.filter(n => n instanceof E).length; }
  setAttribute(k: string,v: string) { this.attributes[k]=v; if(k.startsWith('data-'))this.dataset[data(k)]=v; }
  hasAttribute(k: string) { return k in this.attributes; }
  append(...nodes: (N|string)[]) { for(const n of nodes)if(typeof n==='string')this.textContent+=n;else{n.remove();this.children.push(n);n.parentElement=this;} }
  replaceChildren(...nodes:N[]){for(const n of [...this.children])n.remove();this.textContent='';this.append(...nodes);}
  contains(n:N):boolean{return n===this||this.children.some(c=>c instanceof E&&c.contains(n));}
  matches(s:string):boolean{
    if(s.includes(':not(:disabled)')&&this.disabled)return false;
    if(s.includes(':not([type="hidden"])')&&this.type==='hidden')return false;
    s=s.replace(/:not\([^)]*\)/g,'');const tag=s.match(/^[a-z]+/)?.[0];if(tag&&this.tag!==tag)return false;
    if(s.startsWith('.'))return this.className.split(/\s+/).includes(s.slice(1));
    return [...s.matchAll(/\[([^=\]]+)(?:="([^"]*)")?\]/g)].every(([,k,v])=>{if(k==='open')return this.open;if(k==='hidden')return this.hidden;const a=k!.startsWith('data-')?this.dataset[data(k!)]:this.attributes[k!];return v===undefined?a!==undefined:a===v;});
  }
  querySelectorAll(s:string):E[]{const selectors=s.split(',').map(s=>s.trim()),out:E[]=[];const walk=(p:E)=>{for(const c of p.children)if(c instanceof E){if(selectors.some(s=>s.startsWith(':scope > ')?p===this&&c.matches(s.slice(9)):c.matches(s)))out.push(c);walk(c);}};walk(this);return out;}
  querySelector(s:string):E|null{return this.querySelectorAll(s)[0]??null;}
  closest(s:string):E|null{return this.matches(s)?this:this.parentElement?.closest(s)??null;}
  addEventListener(t:string,f:(e:any)=>void){this.listeners.set(t,[...(this.listeners.get(t)??[]),f]);}
  removeEventListener(t:string,f:(e:any)=>void){this.listeners.set(t,(this.listeners.get(t)??[]).filter(v=>v!==f));}
  emit(t:string,target:E=this,extra:Record<string,unknown>={}){const event={target,defaultPrevented:false,...extra,preventDefault(){this.defaultPrevented=true;},stopPropagation(){}};for(const f of [...(this.listeners.get(t)??[])])f(event);return event;}
  getClientRects(){return this.isConnected&&!this.closest('[hidden]')?[{}]:[];}
  focus(){this.ownerDocument.activeElement=this;}scrollIntoView(){}showModal(){this.open=true;}close(){this.open=false;this.emit('close');}
}
const data=(s:string)=>s.slice(5).replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
class D{
 root=new E(this,'main');activeElement:E|null=null;
 listeners=new Map<string,((event:any)=>void)[]>();
 defaultView={addEventListener:(type:string,listener:(event:any)=>void)=>this.addEventListener('window:'+type,listener),removeEventListener:(type:string,listener:(event:any)=>void)=>this.removeEventListener('window:'+type,listener)};
 addEventListener(type:string,listener:(event:any)=>void){this.listeners.set(type,[...(this.listeners.get(type)??[]),listener]);}
 removeEventListener(type:string,listener:(event:any)=>void){this.listeners.set(type,(this.listeners.get(type)??[]).filter(item=>item!==listener));}
 dispatchEvent(event:Event){for(const listener of [...this.listeners.get(event.type)??[]])listener(event);return true;}
 createElement(t:string){return new E(this,t);}createComment(_t:string){return new N(this);}querySelector(s:string){return this.root.querySelector(s);}
}
const source={version:1,description:'<script>inert text</script>',sections:[{id:'main',title:'Overview',components:['summary']}],actions:[{id:'create',label:'Log something',behavior:'dialog',target:'form'},{id:'overview',label:'Overview',behavior:'navigate',target:'summary'}],theme:{mode:'dark',accent:'green',density:'compact',font:'mono'}};
function fixture(){const d=new D(),root=d.root;root.dataset.presentation=JSON.stringify(source);const header=d.createElement('div');header.dataset.appPresentationHeader='';const parts=d.createElement('div');parts.dataset.documentParts='';const summary=d.createElement('article');summary.dataset.component='summary';const form=d.createElement('article');form.dataset.component='form';const input=d.createElement('input');input.value='Unsent draft';const key=d.createElement('input');key.type='hidden';key.value='original-key';form.append(input,key);parts.append(summary,form);root.append(header,parts);return{d,root,parts,form,input,key};}
function dom(run:()=>void){const prior=Object.getOwnPropertyDescriptor(globalThis,'HTMLElement');Object.defineProperty(globalThis,'HTMLElement',{configurable:true,value:E});try{run();}finally{if(prior)Object.defineProperty(globalThis,'HTMLElement',prior);else Reflect.deleteProperty(globalThis,'HTMLElement');}}
test('closed presentation rejects executable style/URLs/unknown behavior and duplicate components',()=>{
 assert.deepEqual(parsePresentation(JSON.stringify(source)),source);
 for(const bad of [{...source,css:'body{}'},{...source,version:2},{actions:source.actions},{...source,theme:{accent:'url(x)'}},{...source,theme:null},{...source,actions:[{id:'a',label:'Run',behavior:'javascript',target:'form'}]},{...source,actions:[{id:'a',label:'Run',behavior:'navigate',target:'https://foreign.test'}]},{...source,sections:[{id:'a',components:['form','form']}]}])assert.deepEqual(parsePresentation(bad),{});
});
test('dialog moves one form, preserves draft/key and Escape restores focus',()=>dom(()=>{
 const{root,form,input,key}=fixture(),c=presentationFor(root as unknown as HTMLElement),button=root.querySelector('[data-app-action="create"]')!;root.emit('click',button);const dialog=root.querySelector('dialog')!;
 assert.ok(dialog.open);assert.equal(dialog.querySelector('[data-component="form"]'),form);assert.equal(root.querySelectorAll('[data-component="form"]').length,1);assert.equal(input.value,'Unsent draft');assert.equal(key.value,'original-key');assert.equal(input.ownerDocument.activeElement,input);assert.equal(root.dataset.appFont,'mono');
 dialog.emit('cancel');assert.equal(root.querySelector('dialog'),null);assert.ok(form.closest('[data-app-dialog-pool]')?.hidden);assert.equal(input.ownerDocument.activeElement,button);assert.equal(form.querySelector('input'),input);c.dispose();
}));
test('refresh keeps open dialog and preserved form; lease masking clears moved protected content',()=>dom(()=>{
 const{root,parts,form,input}=fixture(),c=presentationFor(root as unknown as HTMLElement);root.emit('click',root.querySelector('[data-app-action="create"]')!);const dialog=root.querySelector('dialog')!;c.beforeRefresh();assert.ok(parts.contains(form));
 const next=root.ownerDocument.createElement('div');next.dataset.documentParts='';const summary=root.ownerDocument.createElement('article');summary.dataset.component='summary';next.append(summary,form);parts.replaceWith(next);c.afterRefresh(JSON.stringify(source));assert.equal(root.querySelector('dialog'),dialog);assert.ok(dialog.contains(form));assert.equal(root.ownerDocument.activeElement,input);
 invalidatePresentation(root as unknown as HTMLElement);next.remove();assert.equal(root.querySelector('dialog'),null);assert.equal(root.querySelector('[data-app-action]'),null);assert.equal(root.querySelector('input'),null);
}));
test('removed action closes dialog; missing target never rebinds or gains a button',()=>dom(()=>{
 const{root}=fixture(),c=presentationFor(root as unknown as HTMLElement);root.emit('click',root.querySelector('[data-app-action="create"]')!);c.beforeRefresh();c.afterRefresh(JSON.stringify({...source,actions:[{id:'create',label:'Other',behavior:'dialog',target:'missing'}]}));assert.equal(root.querySelector('dialog'),null);assert.equal(root.querySelector('[data-app-action]'),null);
}));

test('presentation text bounds count Unicode characters like admission', () => {
  const text = {version:1,description:'😀'.repeat(1000)};
  assert.deepEqual(parsePresentation(text), text);
  assert.deepEqual(parsePresentation({...text,description:'😀'.repeat(1001)}), {});
});

test('default renderer tokens allow local Shape but a published design clears that preview', () => dom(() => {
 const {root,input,key}=fixture();
 applyPresentationTheme(root as unknown as HTMLElement, '{}');
 assert.equal(root.dataset.appPresentation,'default');
 root.dataset.theme='harbor-dark';root.dataset.themeDensity='compact';root.dataset.themePreview='true';
 applyPresentationTheme(root as unknown as HTMLElement, JSON.stringify(source));
 assert.equal(root.dataset.appPresentation,'authored');assert.equal(root.dataset.appMode,'dark');assert.equal(root.dataset.appAccent,'green');
 assert.equal(root.dataset.theme,undefined);assert.equal(root.dataset.themeDensity,undefined);assert.equal(root.dataset.themePreview,undefined);
 assert.equal(input.value,'Unsent draft');assert.equal(key.value,'original-key');
}));
test('all finite themes keep readable text, action labels, focus and input boundaries', () => {
  const css = readFileSync(new URL('../src/styles/presentation.css', import.meta.url), 'utf8');
  const lum = (hex:string) => {const c=hex.slice(1).match(/../g)!.map(v=>parseInt(v,16)/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]!*.2126+c[1]!*.7152+c[2]!*.0722;};
  const ratio=(a:string,b:string)=>{const x=lum(a),y=lum(b);return(Math.max(x,y)+.05)/(Math.min(x,y)+.05);};
  for(const [mode,bg,panel,ink,muted,onAccent,control] of [['light','#ffffff','#f8fafc','#162033','#49576b','#ffffff','#64748b'],['dark','#10171d','#19232c','#f1f5f9','#b4c2d0','#102a31','#94a3b8']]){
    assert.ok(ratio(ink!,panel!)>=4.5);assert.ok(ratio(muted!,panel!)>=4.5);assert.ok(css.includes(`--app-control-line:${control}`));assert.ok(ratio(control!,bg!)>=3);
    const rules=[...css.matchAll(/(\[data-app-mode=dark\])?\[data-app-accent=[a-z]+\] \{ --app-accent:(#[a-f0-9]{6})/g)].filter(m=>(mode==='dark')===!!m[1]);assert.equal(rules.length,8);
    for(const rule of rules){assert.ok(ratio(rule[2]!,onAccent!)>=4.5,`${mode} label ${rule[2]}`);assert.ok(ratio(rule[2]!,bg!)>=3,`${mode} focus ${rule[2]}`);}
  }
});

test('Tab and Shift+Tab wrap visible controls without leaving the component dialog',()=>dom(()=>{
 const {root,input}=fixture();presentationFor(root as unknown as HTMLElement);root.emit('click',root.querySelector('[data-app-action="create"]')!);
 const dialog=root.querySelector('dialog')!,close=dialog.querySelector('.app-dialog-close')!;
 input.focus();assert.equal(dialog.emit('keydown',input,{key:'Tab',shiftKey:false}).defaultPrevented,true);assert.equal(root.ownerDocument.activeElement,close);
 assert.equal(dialog.emit('keydown',close,{key:'Tab',shiftKey:true}).defaultPrevented,true);assert.equal(root.ownerDocument.activeElement,input);
}));

const APP='11111111-1111-4111-8111-111111111111',WORK='22222222-2222-4222-8222-222222222222';
function localStorageFixture(run:(storage:Storage)=>void){
 const before=Object.getOwnPropertyDescriptor(globalThis,'localStorage'), values=new Map<string,string>();
 const storage={getItem:(key:string)=>values.get(key)??null,setItem:(key:string,value:string)=>values.set(key,value),removeItem:(key:string)=>values.delete(key),clear:()=>values.clear(),key:(index:number)=>[...values.keys()][index]??null,get length(){return values.size;}} as Storage;
 Object.defineProperty(globalThis,'localStorage',{configurable:true,value:storage});
 try{run(storage);}finally{if(before)Object.defineProperty(globalThis,'localStorage',before);else Reflect.deleteProperty(globalThis,'localStorage');}
}
function memberFixture(){const f=fixture();f.root.setAttribute('data-document','');f.root.setAttribute('data-app',APP);f.root.setAttribute('data-work',WORK);return f;}

test('visibility storage accepts bounded IDs only and isolates exact app/work',()=>localStorageFixture(storage=>{
 assert.equal(saveHiddenAppComponents(APP,WORK,['summary','form','summary'],undefined,storage),true);
 assert.deepEqual([...hiddenAppComponents(APP,WORK,storage)],['form','summary']);
 assert.deepEqual([...hiddenAppComponents(WORK,APP,storage)],[]);
 assert.deepEqual([...hiddenAppComponents('invalid',WORK,storage)],[]);
 const key=storage.key(0)!;assert.equal(storage.getItem(key),'["form","summary"]');
 for(const invalid of [['name with spaces'],['../path'],Array.from({length:65},(_,i)=>`part_${i}`)])assert.equal(saveHiddenAppComponents(APP,WORK,invalid,undefined,storage),false);
 assert.equal(saveHiddenAppComponents(APP,WORK,['form'],undefined,{setItem(){throw Error('blocked');}}),false);
 for(const raw of ['{"hidden":["form"]}','["form",1]','["<script>"]',' '.repeat(8193)]){storage.setItem(key,raw);assert.deepEqual([...hiddenAppComponents(APP,WORK,storage)],[]);}
}));

test('member preferences hide sections and actions without removing form nodes, and restore on the same node',()=>dom(()=>localStorageFixture(storage=>{
 const{d,root,form,input,key}=memberFixture();const controller=presentationFor(root as unknown as HTMLElement);
 root.emit('click',root.querySelector('[data-app-action="create"]')!);assert.ok(root.querySelector('dialog'));
 assert.equal(saveHiddenAppComponents(APP,WORK,['form','summary'],d as unknown as Document,storage),true);
 assert.equal(root.querySelector('dialog'),null,'hiding the open form closes only its component dialog');
 assert.equal(form.hidden,true);assert.equal(root.querySelector('[data-app-section]')?.hidden,true);
 assert.equal(root.querySelector('[data-app-action]'),null);
 assert.equal(form.querySelector('input'),input);assert.equal(input.value,'Unsent draft');assert.equal(key.value,'original-key');
 assert.equal(root.querySelectorAll('[data-component="form"]').length,1);
 assert.equal(appComponentVisible(APP,WORK,form as unknown as HTMLElement),false);
 saveHiddenAppComponents(APP,WORK,[],d as unknown as Document,storage);
 assert.equal(form.hidden,false);assert.equal(root.querySelector('[data-app-section]')?.hidden,false);
 assert.ok(root.querySelector('[data-app-action="create"]'));assert.equal(input.value,'Unsent draft');
 controller.dispose();
})));

test('preferences survive another member page/controller and storage events, but guest surfaces ignore them',()=>dom(()=>localStorageFixture(storage=>{
 saveHiddenAppComponents(APP,WORK,['summary'],undefined,storage);
 const first=memberFixture(),a=presentationFor(first.root as unknown as HTMLElement);
 assert.equal(first.root.querySelector('[data-component="summary"]')?.hidden,true);
 const second=memberFixture(),b=presentationFor(second.root as unknown as HTMLElement);
 assert.equal(second.root.querySelector('[data-component="summary"]')?.hidden,true);
 saveHiddenAppComponents(APP,WORK,[],undefined,storage);
 second.d.dispatchEvent(new Event('window:storage'));
 // Real StorageEvent supplies a key; null means another tab cleared storage.
 const event=new Event('window:storage');Object.defineProperty(event,'key',{value:null});second.d.dispatchEvent(event);
 assert.equal(second.root.querySelector('[data-component="summary"]')?.hidden,false);
 saveHiddenAppComponents(APP,WORK,['form','summary'],undefined,storage);
 for(const attribute of ['data-shared-page','data-connected-app']){
  const guest=memberFixture();guest.root.setAttribute(attribute,'');const c=presentationFor(guest.root as unknown as HTMLElement);
  assert.equal(guest.form.hidden,false);assert.equal(guest.root.querySelector('[data-component="summary"]')?.hidden,false);
  assert.ok(guest.root.querySelector('[data-app-action="create"]'));c.dispose();
 }
 a.dispose();b.dispose();assert.equal(first.root.querySelector('[data-component="summary"]')?.hidden,false,'disposing local presentation restores only its own hidden flags before view moves');
})));

// The focused checks of the 2026-12-03 composed-app closure (APP-155 boxes 2 to 4,
// APP-156 boxes 2, 3 and 7, APP-157 box 5). They drive the one dispatcher above.
const CSS = () => readFileSync(new URL('../src/styles/presentation.css', import.meta.url), 'utf8');
function withoutRequests(run: (requests: unknown[]) => void) {
  const prior = Object.getOwnPropertyDescriptor(globalThis, 'fetch'), requests: unknown[] = [];
  Object.defineProperty(globalThis, 'fetch', { configurable: true, writable: true, value: (...call: unknown[]) => { requests.push(call); return Promise.reject(new Error('no request is expected here')); } });
  try { run(requests); } finally { if (prior) Object.defineProperty(globalThis, 'fetch', prior); else Reflect.deleteProperty(globalThis, 'fetch'); }
}
/** An app of any domain: one form (a field and its hidden command key) and read components. */
function appFixture(definition: object, formId: string, readIds: string[]) {
  const d = new D(), root = d.root; root.dataset.presentation = JSON.stringify(definition);
  const header = d.createElement('div'); header.dataset.appPresentationHeader = '';
  const parts = d.createElement('div'); parts.dataset.documentParts = '';
  const components = new Map<string, E>();
  for (const id of [...readIds, formId]) { const part = d.createElement('article'); part.dataset.component = id; components.set(id, part); parts.append(part); }
  const input = d.createElement('input'); input.value = 'Unsent draft'; const key = d.createElement('input'); key.type = 'hidden'; key.value = 'original-key';
  components.get(formId)!.append(input, key); root.append(header, parts);
  return { root, parts, components, input, key };
}

test('a definition without presentation keeps every component in place and shows no action', () => dom(() => withoutRequests(requests => {
  const { root, parts, form, input, key } = fixture(), summary = parts.children[0]; root.dataset.presentation = '{}';
  const c = presentationFor(root as unknown as HTMLElement);
  assert.equal(root.dataset.appPresentation, 'default');
  assert.deepEqual([root.dataset.appMode, root.dataset.appAccent, root.dataset.appDensity, root.dataset.appFont], ['default', 'default', 'default', 'default']);
  assert.equal(parts.children.length, 2); assert.equal(parts.children[0], summary); assert.equal(parts.children[1], form);
  assert.equal(root.querySelector('[data-app-section]'), null); assert.equal(root.querySelector('[data-app-dialog-pool]'), null);
  assert.equal(form.hidden, false); assert.equal(input.value, 'Unsent draft'); assert.equal(key.value, 'original-key');
  // No action is declared, so no button exists; the empty area takes no room.
  assert.equal(root.querySelector('[data-app-action]'), null);
  assert.equal(root.querySelector('[data-app-actions]')!.children.length, 0);
  assert.equal(root.querySelector('.app-description')!.hidden, true);
  assert.ok(CSS().includes('.app-actions:empty { display:none; }'));
  assert.equal(root.querySelector('dialog'), null); assert.equal(requests.length, 0); c.dispose();
})));

test('one dispatcher serves two unrelated apps from their definitions alone', () => dom(() => withoutRequests(requests => {
  const expenses = { version: 1, sections: [{ id: 'main', components: ['spending'] }], actions: [
    { id: 'primary', label: 'New expense', behavior: 'dialog', target: 'expense_form' }, { id: 'see', label: 'See spending', behavior: 'navigate', target: 'spending' }] };
  const stock = { version: 1, sections: [{ id: 'main', components: ['stock_levels'] }], actions: [
    { id: 'primary', label: 'Receive stock', behavior: 'dialog', target: 'stock_form' }, { id: 'who', label: 'Customer details', behavior: 'dialog', target: 'customer_details' },
    { id: 'see', label: 'Stock levels', behavior: 'navigate', target: 'stock_levels' }] };
  for (const [definition, formId, readIds] of [[expenses, 'expense_form', ['spending']], [stock, 'stock_form', ['stock_levels', 'customer_details']]] as const) {
    const { root, components, input, key } = appFixture(definition, formId, [...readIds]);
    const c = presentationFor(root as unknown as HTMLElement);
    // Labels, order and behaviors are the definition's, nothing more.
    assert.deepEqual(root.querySelectorAll('[data-app-action]').map(button => [button.dataset.appAction, button.textContent, button.attributes['aria-haspopup'] ?? '']),
      definition.actions.map(action => [action.id, action.label, action.behavior === 'dialog' ? 'dialog' : '']));
    for (const action of definition.actions) {
      const target = components.get(action.target)!;
      root.emit('click', root.querySelector(`[data-app-action="${action.id}"]`)!);
      const dialog = root.querySelector('dialog');
      if (action.behavior === 'navigate') { assert.equal(dialog, null); assert.equal(root.ownerDocument.activeElement, target); continue; }
      assert.ok(dialog?.open); assert.equal(dialog.attributes['aria-label'], action.label);
      // Exactly the declared component moved in, and no second copy exists.
      assert.equal(dialog.querySelector('[data-component]'), target); assert.equal(root.querySelectorAll(`[data-component="${action.target}"]`).length, 1);
      dialog.emit('cancel'); assert.equal(root.querySelector('dialog'), null);
    }
    assert.equal(input.value, 'Unsent draft'); assert.equal(key.value, 'original-key'); assert.equal(requests.length, 0); c.dispose();
  }
  // The dispatcher, the editor and the native header name no app domain.
  for (const file of ['presentation.ts', 'editor.ts', 'header.tsx'])
    assert.doesNotMatch(readFileSync(new URL(`../src/presentation/${file}`, import.meta.url), 'utf8'), /dining|meal|restaurant|expense|equipment/i, file);
})));

test('a forged button and a reader projection open nothing and send nothing', () => dom(() => withoutRequests(requests => {
  // What the server releases to a reader who is not given the form: its action is gone.
  const reader = { ...source, actions: source.actions.filter(action => action.target !== 'form') };
  const { root, parts, form, input, key } = fixture(); root.dataset.presentation = JSON.stringify(reader);
  const c = presentationFor(root as unknown as HTMLElement);
  assert.deepEqual(root.querySelectorAll('[data-app-action]').map(button => button.dataset.appAction), ['overview']);
  for (const forged of ['create', 'unknown', '../other_work', '']) {
    const button = root.ownerDocument.createElement('button'); button.dataset.appAction = forged; parts.append(button);
    const event = root.emit('click', button);
    assert.equal(event.defaultPrevented, false, forged); assert.equal(root.querySelector('dialog'), null, forged);
    assert.equal(root.querySelectorAll('[data-component="form"]').length, 1); assert.ok(parts.contains(form));
    button.remove();
  }
  // The permitted read navigation still works, and nothing was submitted or requested.
  root.emit('click', root.querySelector('[data-app-action="overview"]')!);
  assert.equal(root.ownerDocument.activeElement, root.querySelector('[data-component="summary"]')); assert.equal(root.querySelector('dialog'), null);
  assert.equal(input.value, 'Unsent draft'); assert.equal(key.value, 'original-key'); assert.equal(requests.length, 0); c.dispose();
  // Opening, closing and reopening the declared form sends nothing either.
  const member = fixture(), m = presentationFor(member.root as unknown as HTMLElement);
  for (let round = 0; round < 3; round++) {
    member.root.emit('click', member.root.querySelector('[data-app-action="create"]')!);
    const dialog = member.root.querySelector('dialog')!; assert.equal(dialog.querySelector('[data-component="form"]'), member.form);
    dialog.emit('cancel'); assert.equal(member.root.querySelector('dialog'), null);
  }
  assert.equal(member.key.value, 'original-key'); assert.equal(member.input.value, 'Unsent draft'); assert.equal(requests.length, 0); m.dispose();
})));

test('no theme combination changes the actions, the dialog or the invalidation', () => dom(() => {
  const modes = ['default', 'light', 'dark'], accents = ['default', 'green', 'crimson', 'amber', 'cyan', 'violet', 'rose', 'ice', 'slate'];
  const densities = ['default', 'compact', 'comfortable', 'spacious'], fonts = [undefined, 'default', 'mono'];
  let combinations = 0;
  for (const mode of modes) for (const accent of accents) for (const density of densities) for (const font of fonts) {
    const theme = font === undefined ? { mode, accent, density } : { mode, accent, density, font };
    const { root, form, input, key } = fixture(); root.dataset.presentation = JSON.stringify({ ...source, theme });
    const c = presentationFor(root as unknown as HTMLElement);
    assert.deepEqual([root.dataset.appMode, root.dataset.appAccent, root.dataset.appDensity, root.dataset.appFont], [mode, accent, density, font ?? 'default']);
    assert.deepEqual(root.querySelectorAll('[data-app-action]').map(button => [button.dataset.appAction, button.textContent]), [['create', 'Log something'], ['overview', 'Overview']]);
    root.emit('click', root.querySelector('[data-app-action="create"]')!);
    const dialog = root.querySelector('dialog')!; assert.ok(dialog.open); assert.ok(dialog.contains(form));
    // Losing authority clears the header, the dialog and the definition under every theme.
    invalidatePresentation(root as unknown as HTMLElement);
    assert.equal(root.querySelector('dialog'), null); assert.equal(root.querySelector('[data-app-action]'), null); assert.equal(root.dataset.presentation, '{}');
    assert.equal(input.value, 'Unsent draft'); assert.equal(key.value, 'original-key'); c.dispose(); combinations++;
  }
  // 324 theme objects: 216 distinct token combinations (3 modes, 9 accents, 4 densities, 2 fonts), each also run with the font left out.
  assert.equal(combinations, 3 * 9 * 4 * 3);
  // A token outside the lists is no theme at all: the whole presentation falls back.
  for (const theme of [{ mode: 'dark', accent: 'green', density: 'compact', font: 'serif' }, { mode: 'dark;--app-ink:url(x)' }, { accent: 'green', onclick: 'x' }, { density: '0' }]) {
    const { root } = fixture(); applyPresentationTheme(root as unknown as HTMLElement, JSON.stringify({ ...source, theme }));
    assert.deepEqual([root.dataset.appPresentation, root.dataset.appMode, root.dataset.appAccent, root.dataset.appDensity, root.dataset.appFont], ['default', 'default', 'default', 'default', 'default']);
  }
}));

test('reduced motion and the narrow layout cover the composed app and its dialog whatever the theme', () => {
  const css = CSS();
  const reduced = css.split('\n').find(line => line.startsWith('@media(prefers-reduced-motion:reduce)')) ?? '';
  assert.equal(reduced, '@media(prefers-reduced-motion:reduce) { .composed-app *,.app-component-dialog * { scroll-behavior:auto;transition:none!important;animation:none!important; } }');
  const narrow = css.split('\n').find(line => line.startsWith('@media(max-width:640px)')) ?? '';
  for (const rule of ['.app-section-grid { grid-template-columns:minmax(0,1fr); }', '.app-section-grid>[data-component] { grid-column:1!important; }', '.app-component-dialog { width:calc(100vw - 1rem);max-height:calc(100dvh - 1rem); }'])
    assert.ok(narrow.includes(rule), rule);
  // Neither rule is keyed on a theme token, so no published theme can switch it off.
  assert.doesNotMatch(reduced + narrow, /data-app-(mode|accent|density|font)/);
  // No theme rule sets motion back or hides the focus ring, a receipt or a refusal.
  for (const line of css.split('\n').filter(line => /\[data-app-(mode|accent|density|font)=/.test(line)))
    assert.doesNotMatch(line, /transition|animation|outline:\s*(none|0)|display:\s*none|visibility:\s*hidden|pointer-events/, line);
});

test('accent text, refusals and muted text keep 4.5:1 on the page and the panel for every accent and mode', () => {
  const css = CSS();
  const lum = (hex: string) => { const c = hex.slice(1).match(/../g)!.map(v => parseInt(v, 16) / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return c[0]! * .2126 + c[1]! * .7152 + c[2]! * .0722; };
  const ratio = (a: string, b: string) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
  const long = (hex: string) => hex.length === 7 ? hex : '#' + [...hex.slice(1)].map(c => c + c).join('');
  const base = (selector: string) => { const line = css.split('\n').find(line => line.startsWith(selector + ' {')) ?? ''; return (name: string) => long(line.match(new RegExp(`--app-${name}:(#[a-f0-9]{3,6})`))![1]!); };
  let measured = 0;
  for (const [mode, token] of [['light', base('.composed-app,[data-presentation]')], ['dark', base('[data-app-mode=dark]')]] as const) {
    const grounds = [token('bg'), token('panel')];
    // Links and receipt summaries draw the accent; refusals draw --app-bad; labels and states draw the muted ink.
    const accents = [token('accent'), ...[...css.matchAll(/(\[data-app-mode=dark\])?\[data-app-accent=[a-z]+\] \{ --app-accent:(#[a-f0-9]{6})/g)].filter(m => (mode === 'dark') === !!m[1]).map(m => m[2]!)];
    assert.equal(accents.length, 9, mode);
    for (const ground of grounds) for (const ink of [...accents, token('bad'), token('muted'), token('ink')]) { assert.ok(ratio(ink, ground) >= 4.5, `${mode} ${ink} on ${ground}`); measured++; }
  }
  assert.equal(measured, 2 * 2 * 12);
});

// APP-170 (contract edition impl-2026-12-03.2): published hiding is part of the saved design. The server projects it
// for what each response releases; the one controller applies it on every surface.
import { publishedHiddenComponents } from '../src/presentation/presentation.ts';
import { hiddenProblem, publishedHiddenMember } from '../src/presentation/editor.ts';
// What the projection sends for a design that hides the form: it is out of the sections and has no button.
const hidingForm={version:1,description:'Design',sections:[{id:'main',title:'Overview',components:['summary']}],actions:[{id:'overview',label:'Overview',behavior:'navigate',target:'summary'}],theme:{mode:'dark',accent:'green',density:'compact',font:'mono'},hidden:['form']};

test('a design names hidden components as a bounded list of distinct IDs and nothing else',()=>{
 assert.deepEqual(parsePresentation(JSON.stringify(hidingForm)),hidingForm);
 assert.deepEqual([...publishedHiddenComponents(JSON.stringify(hidingForm))],['form']);
 assert.deepEqual([...publishedHiddenComponents(JSON.stringify(source))],[]);
 assert.deepEqual([...publishedHiddenComponents('not json')],[]);
 for(const hidden of [[],['form','form'],['Form'],['https://foreign.test'],[{id:'form'}],'form',Array.from({length:24},(_,i)=>`part_${i}`)])
  assert.deepEqual(parsePresentation({...source,hidden}),{},JSON.stringify(hidden));
 assert.deepEqual(parsePresentation({...source,sections:[{id:'main',components:['summary'],hidden:true}]}),{});
});

test('published hiding applies on the member, shared and connected surfaces and keeps the hidden form and its unsent values',()=>dom(()=>{
 for(const attribute of [null,'data-shared-page','data-connected-app']){
  const{root,form,input,key}=memberFixture();if(attribute)root.setAttribute(attribute,'');
  root.dataset.presentation=JSON.stringify(hidingForm);
  const controller=presentationFor(root as unknown as HTMLElement);
  assert.equal(form.hidden,true,String(attribute));assert.equal(form.dataset.appPublishedHidden,'true');assert.equal(form.dataset.appLocalHidden,undefined);
  assert.equal(root.querySelector('[data-component="summary"]')?.hidden,false);
  assert.equal(root.querySelector('[data-app-section]')?.hidden,false);
  assert.equal(root.querySelector('[data-app-action="create"]'),null,'no button opens a hidden component');
  assert.ok(root.querySelector('[data-app-action="overview"]'));
  // Hidden is not removed: the same node, once, with its draft and its idempotency key.
  assert.equal(root.querySelectorAll('[data-component="form"]').length,1);assert.equal(form.querySelector('input'),input);
  assert.equal(input.value,'Unsent draft');assert.equal(key.value,'original-key');
  // A later design shows it again: the same node comes back with what was typed.
  controller.beforeRefresh();controller.afterRefresh(JSON.stringify(source));
  assert.equal(form.hidden,false);assert.equal(form.dataset.appPublishedHidden,undefined);
  assert.ok(root.querySelector('[data-app-action="create"]'));
  assert.equal(root.querySelectorAll('[data-component="form"]').length,1);assert.equal(input.value,'Unsent draft');assert.equal(key.value,'original-key');
  controller.dispose();
 }
}));

test('hiding the open dialog component for everyone closes its dialog and keeps the form',()=>dom(()=>{
 const{root,form,input}=memberFixture();const controller=presentationFor(root as unknown as HTMLElement);
 root.emit('click',root.querySelector('[data-app-action="create"]')!);assert.ok(root.querySelector('dialog'));
 controller.beforeRefresh();controller.afterRefresh(JSON.stringify(hidingForm));
 assert.equal(root.querySelector('dialog'),null);assert.equal(form.hidden,true);assert.equal(input.value,'Unsent draft');
 assert.equal(root.querySelectorAll('[data-component="form"]').length,1);controller.dispose();
}));

test('a personal preference adds to the saved design and never shows what the design hides',()=>dom(()=>localStorageFixture(storage=>{
 const{d,root,form}=memberFixture();root.dataset.presentation=JSON.stringify(hidingForm);
 const summary=root.querySelector('[data-component="summary"]')!;
 const controller=presentationFor(root as unknown as HTMLElement);
 assert.equal(saveHiddenAppComponents(APP,WORK,['summary'],d as unknown as Document,storage),true);
 assert.equal(summary.hidden,true);assert.equal(summary.dataset.appLocalHidden,'true');assert.equal(form.hidden,true);
 assert.equal(root.querySelector('[data-app-section]')?.hidden,true);
 // Clearing the personal preference shows the member's own choice again, not the design's.
 assert.equal(saveHiddenAppComponents(APP,WORK,[],d as unknown as Document,storage),true);
 assert.equal(summary.hidden,false);assert.equal(form.hidden,true);assert.equal(form.dataset.appPublishedHidden,'true');
 // A guest surface ignores the personal preference and still follows the design.
 saveHiddenAppComponents(APP,WORK,['summary'],undefined,storage);
 const guest=memberFixture();guest.root.setAttribute('data-shared-page','');guest.root.dataset.presentation=JSON.stringify(hidingForm);
 const shared=presentationFor(guest.root as unknown as HTMLElement);
 assert.equal(guest.root.querySelector('[data-component="summary"]')?.hidden,false);assert.equal(guest.form.hidden,true);
 shared.dispose();controller.dispose();
 assert.equal(form.hidden,false,'disposing restores only the flags this controller set');
})));

test('canvas views read the saved design of the exact app and work',()=>dom(()=>localStorageFixture(()=>{
 const{d,root,form}=memberFixture();root.dataset.presentation=JSON.stringify(hidingForm);
 const summary=root.querySelector('[data-component="summary"]')!;
 (d as unknown as {querySelectorAll:(s:string)=>E[]}).querySelectorAll=(s:string)=>[...(d.root.matches(s)?[d.root]:[]),...d.root.querySelectorAll(s)];
 assert.equal(appComponentVisible(APP,WORK,form as unknown as HTMLElement),false);
 assert.equal(appComponentVisible(APP,WORK,summary as unknown as HTMLElement),true);
 // Another work of the same app, or another app, has its own design.
 assert.equal(appComponentVisible(APP,APP,form as unknown as HTMLElement),true);
 assert.equal(appComponentVisible(WORK,WORK,form as unknown as HTMLElement),true);
 root.dataset.presentation=JSON.stringify(source);
 assert.equal(appComponentVisible(APP,WORK,form as unknown as HTMLElement),true);
 // A bare card without a document is judged by the personal preference alone, as before.
 assert.equal(appComponentVisible(APP,WORK,{dataset:{component:'form'}} as unknown as HTMLElement),true);
})));

test('the editor sends hidden components in one order and explains what it cannot save',()=>{
 const components=[{id:'summary',title:'Summary',kind:'record_summary'},{id:'form',title:'Add entry',kind:'form'},{id:'ledger',title:'History',kind:'records_list'}];
 assert.deepEqual(publishedHiddenMember(components,new Set()),{});
 assert.deepEqual(publishedHiddenMember(components,new Set(['summary','ledger','gone'])),{hidden:['ledger','summary']});
 const sections=[{id:'main',components:['summary','ledger']}];
 const dialog=[{id:'create',label:'Add entry',behavior:'dialog' as const,target:'form'}];
 assert.equal(hiddenProblem(components,sections,dialog,new Set()),null);
 assert.equal(hiddenProblem(components,sections,dialog,new Set(['ledger'])),null);
 assert.match(hiddenProblem(components,sections,dialog,new Set(['form']))!,/The button Add entry opens Add entry/);
 assert.match(hiddenProblem(components,sections,[],new Set(['form']))!,/Place Add entry in a section/);
 assert.match(hiddenProblem(components,sections,dialog,new Set(['summary','ledger']))!,/Show at least one component/);
 assert.equal(hiddenProblem(components,[{id:'main',components:['summary','ledger','form']}],[],new Set(['form','ledger'])),null);
});
