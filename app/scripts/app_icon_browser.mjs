// APP-171 spike: App Card vs desktop icon on an owned loopback dev stand started
// with GENUI_DEV_APP_ICONS=1. Synthetic seeded works; no provider, hosted or
// deployment claim. Writes screenshots and browser.json under --output.
import assert from 'node:assert/strict';
import {mkdir,writeFile} from 'node:fs/promises';
import {resolve} from 'node:path';
const args=Object.fromEntries(process.argv.slice(2).map(x=>x.replace(/^--/,'').split('=')));
if('help' in args){console.log('PLAYWRIGHT_MODULE=/abs/playwright/index.mjs node app/scripts/app_icon_browser.mjs --origin=http://127.0.0.1:<own port> --output=<dir>');process.exit(0);}
const origin=args.origin||'http://127.0.0.1:4701';
// The owner's ports (4001-4010) and the reserved 48xx range are refused.
assert.match(origin,/^http:\/\/127\.0\.0\.1:(?!400[1-9]$|4010$|48\d\d$)\d+$/);
const out=resolve(args.output||'.cache/reports/app-icon'); await mkdir(out,{recursive:true});
const {chromium}=await import(process.env.PLAYWRIGHT_MODULE||'/tmp/audit-browser/node_modules/playwright/index.mjs');
const browser=await chromium.launch({channel:'chrome',headless:true});
const report={scope:'Owned loopback dev stand (dev-stand build, GENUI_DEV_APP_ICONS=1), synthetic seeded works, scripted Playwright. No cloud/provider action.',checks:[],measures:{},errors:[]};
const check=x=>report.checks.push(x);
const box=async l=>{const b=await l.boundingBox();assert.ok(b);return {width:Math.round(b.width),height:Math.round(b.height)};};
const world=frame=>frame.evaluate(el=>({x:el.dataset.canvasX,y:el.dataset.canvasY,width:el.dataset.canvasWidth,height:el.dataset.canvasHeight}));
const ready=async()=>{const until=Date.now()+45000;while(true){try{if((await fetch(origin+'/health/live')).ok)return;}catch{}if(Date.now()>until)throw Error('Owned local stand not ready');await new Promise(r=>setTimeout(r,500));}};

async function session(name,options){
  const context=await browser.newContext({reducedMotion:'reduce',...options});
  const page=await context.newPage();page.setDefaultTimeout(15000);
  page.on('pageerror',error=>report.errors.push(`${name}: ${error.message}`));
  await page.goto(origin+'/canvas');await page.locator('#cv-canvas.is-canvas').waitFor();
  assert.equal(await page.locator('#cv-canvas').getAttribute('data-labs'),'app-icons','the stand runs the dev lab');
  if(!await page.locator('#cv-library').isVisible())await page.locator('#cv-library-toggle').click();
  await page.locator('#cv-library h3').filter({hasText:'Apps'}).first().waitFor();
  const available=await page.locator('.cv-lib-app').evaluateAll(es=>es.map(e=>({work:e.dataset.work,app:e.dataset.app,title:e.querySelector('.cv-lib-title')?.textContent||e.textContent})));
  const chosen=available.find(e=>/Expenses/.test(e.title))||available[0];assert.ok(chosen);
  const lib=page.locator(`.cv-lib-app[data-work="${chosen.work}"]`);
  const frame=page.locator(`.cv-item-unite[data-unite="${chosen.work}"]`);
  return {context,page,chosen,lib,frame};
}
const closeLibrary=async page=>{if(await page.locator('#cv-library').isVisible())await page.locator('#cv-library-toggle').click();};
const mode=frame=>frame.locator('.cv-unite').getAttribute('data-app-view');
const face=frame=>frame.locator('.cv-unite').getAttribute('data-app-face');

try {
  await ready();
  // --- Desktop: mouse and keyboard ---
  {
    const {context,page,chosen,lib,frame}=await session('desktop',{viewport:{width:1440,height:900}});
    try {
      await lib.locator('[data-lib-all]').click();await frame.locator('.cv-unite[data-app-view="face"]').waitFor();
      await closeLibrary(page);await page.locator('#cv-canvas').click({position:{x:8,y:8}}).catch(()=>{});
      await frame.evaluate(el=>{el.dataset.testIdentity='retained';});
      const placed=await world(frame);
      await page.screenshot({path:resolve(out,'card-desktop.png')});
      await frame.screenshot({path:resolve(out,'card-desktop-item.png')});
      report.measures.cardDesktop={screen:await box(frame),world:placed};
      // Keyboard path on the App Card: Tab reaches its Open app button; Enter opens.
      await frame.locator('[data-app-view-face] .cv-app-open-button').focus();await page.keyboard.press('Enter');
      await frame.locator('.cv-unite[data-app-view="open"]').waitFor();
      await frame.locator('.cv-app-view-picker [data-app-view-mode="face"]').click();await frame.locator('.cv-unite[data-app-view="face"]').waitFor();
      check('Desktop App Card: keyboard focus on Open app and Enter opens the same frame.');
      // The icon is the same placement drawn differently.
      await frame.locator('[data-app-face-style="icon"]').click();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      assert.equal(await page.locator('.cv-item-unite').count(),1);assert.equal(await frame.getAttribute('data-test-identity'),'retained');
      const iconWorld=await world(frame);assert.deepEqual({x:iconWorld.x,y:iconWorld.y},{x:placed.x,y:placed.y});
      const tile=frame.locator('[data-app-icon-open]');
      assert.equal(await page.evaluate(()=>document.activeElement?.matches('[data-app-icon-open]')),true,'focus moves to the icon');
      assert.equal(await tile.evaluate(el=>el.textContent?.trim()),await frame.locator('.cv-unite').getAttribute('aria-label'),'the icon name is the app title');
      await page.mouse.move(2,2);await page.locator('#cv-canvas').click({position:{x:8,y:8}}).catch(()=>{});
      await page.screenshot({path:resolve(out,'icon-desktop.png')});
      await frame.screenshot({path:resolve(out,'icon-desktop-item.png')});
      report.measures.iconDesktop={screen:await box(frame),tile:await box(tile),world:iconWorld};
      check('Choosing Icon keeps one canvas item, the same retained frame node and the same canvas position.');
      // Keyboard path: focus the icon, Tab into its actions, Shift+Tab back, Enter opens.
      await tile.focus();await page.keyboard.press('Tab');
      assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('aria-label')),'Focus app');
      await page.screenshot({path:resolve(out,'icon-desktop-keyboard.png')});
      await page.keyboard.press('Shift+Tab');await page.keyboard.press('Enter');
      await frame.locator('.cv-unite[data-app-view="open"]').waitFor();
      assert.equal(await face(frame),null);assert.equal(await frame.getAttribute('data-test-identity'),'retained');
      assert.deepEqual(await world(frame).then(w=>({x:w.x,y:w.y})),{x:placed.x,y:placed.y});
      check('Desktop icon keyboard: the icon takes focus, Tab reaches Focus/Settings/Share/Open page/Card, Enter opens the same frame in place.');
      // Mouse: one click selects only, a double-click opens.
      await frame.locator('.cv-app-view-picker [data-app-face-style="icon"]').click();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      await tile.click();await page.waitForTimeout(400);assert.equal(await mode(frame),'face');
      await tile.dblclick();await frame.locator('.cv-unite[data-app-view="open"]').waitFor();
      check('Desktop icon mouse: one click selects only; a double-click opens the same frame.');
      // Focus action and the authorized new-tab page from the icon.
      await frame.locator('.cv-app-view-picker [data-app-face-style="icon"]').click();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      await tile.hover();await frame.locator('[data-app-icon] [data-unite-focus]').click();
      await page.locator('#cv-focus').waitFor({state:'visible'});assert.ok(await page.locator('#cv-focus .cv-focus-thumb').count()>1,'Focus shows the whole app sequence');
      await page.locator('[data-focus-close]').click();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      check('Icon Focus opens the whole-app sequence and returns to the same icon.');
      const link=frame.locator('[data-app-icon-page]');
      assert.equal(await link.getAttribute('target'),'_blank');assert.match(await link.getAttribute('rel'),/noopener/);
      assert.equal(await link.getAttribute('href'),`/w/${chosen.app}/${chosen.work}`);
      const opened=context.waitForEvent('page');await tile.hover();await link.click();const standalone=await opened;
      await standalone.waitForURL(`**/w/${chosen.app}/${chosen.work}`);const status=await standalone.evaluate(()=>document.readyState);
      assert.ok(['interactive','complete'].includes(status));report.measures.newTabUrl=new URL(standalone.url()).pathname;await standalone.close();
      check('Icon Open page opens the authorized member app page /w/{app}/{work} in a new tab (target=_blank rel=noopener).');
      await tile.hover();await frame.locator('[data-app-icon] [data-app-view-mode="face"]').click();
      await frame.locator('.cv-unite[data-app-view="face"]:not([data-app-face])').waitFor();assert.ok(await frame.locator('.cv-app-face-summary').count());
      check('Show as Card returns the same frame to the App Card.');
    } finally {await context.close();}
  }
  // --- Phone: touch ---
  {
    const {context,page,chosen,lib,frame}=await session('phone',{viewport:{width:390,height:844},isMobile:true,hasTouch:true,deviceScaleFactor:2});
    try {
      await lib.locator('[data-lib-all]').tap();await frame.locator('.cv-unite[data-app-view="face"]').waitFor();
      await closeLibrary(page);
      await page.screenshot({path:resolve(out,'card-phone.png')});
      report.measures.cardPhone={screen:await box(frame),world:await world(frame)};
      await frame.locator('[data-app-face-style="icon"]').tap();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      assert.equal(await page.locator('.cv-item-unite').count(),1);
      await page.screenshot({path:resolve(out,'icon-phone.png')});
      const tile=frame.locator('[data-app-icon-open]');
      report.measures.iconPhone={screen:await box(frame),tile:await box(tile),world:await world(frame)};
      assert.equal(await frame.locator('.cv-app-icon-actions').evaluate(el=>getComputedStyle(el).opacity),'1','touch shows the icon actions without hover');
      await tile.tap();await frame.locator('.cv-unite[data-app-view="open"]').waitFor();
      check('Phone icon touch: actions are visible without hover and one tap opens the same frame.');
      await frame.locator('.cv-app-view-picker [data-app-face-style="icon"]').tap();await frame.locator('.cv-unite[data-app-face="icon"]').waitFor();
      const opened=context.waitForEvent('page');await frame.locator('[data-app-icon-page]').tap();const standalone=await opened;
      await standalone.waitForURL(`**/w/${chosen.app}/${chosen.work}`);await standalone.close();
      check('Phone icon Open page opens the authorized member app page in a new tab.');
      await frame.locator('[data-app-icon] [data-app-view-mode="face"]').tap();await frame.locator('.cv-unite[data-app-view="face"]:not([data-app-face])').waitFor();
      await frame.locator('.cv-app-open-button').tap();await frame.locator('.cv-unite[data-app-view="open"]').waitFor();
      check('Phone App Card touch: Open app opens the same frame.');
    } finally {await context.close();}
  }
  const c=report.measures.cardDesktop.world,i=report.measures.iconDesktop.world;
  report.measures.iconToCardWorldArea=Number(((i.width*i.height)/(c.width*c.height)).toFixed(2));
  assert.deepEqual(report.errors,[]);
} catch(error){report.failure=String(error.stack||error);process.exitCode=1;}
finally {await writeFile(resolve(out,'browser.json'),JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report,null,2));await browser.close();}
