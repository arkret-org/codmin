// Measure release artifacts outside the mocked administration routes.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const [dist, url] = process.argv.slice(2);
assert(dist && url, 'Usage: node scripts/check-startup.cjs <dist> <local SPA URL>');
const wasm = path.join(dist, 'pkg', 'codmin_bg.wasm');
const budgets = [[wasm, 10_000_000], [wasm + '.br', 2_000_000]];
for (const [file, limit] of budgets) {
  const size = fs.statSync(file).size;
  console.log(file, size, 'bytes');
  assert(size > 0 && size <= limit, file + ' exceeds budget or is empty');
}

async function sample(browser) {
  const context = await browser.newContext({ locale: 'en-US', serviceWorkers: 'block' });
  try {
    const page = await context.newPage();
    const session = await context.newCDPSession(page);
    await session.send('Network.enable');
    await session.send('Network.setCacheDisabled', { cacheDisabled: true });
    await session.send('Emulation.setCPUThrottlingRate', { rate: 4 });
    await session.send('Network.emulateNetworkConditions', {
      offline: false, latency: 80, downloadThroughput: 1_250_000, uploadThroughput: 500_000,
    });
    const requests = [];
    page.on('request', req => requests.push(new URL(req.url()).pathname));
    const bundle = page.waitForResponse(res => new URL(res.url()).pathname === '/pkg/codmin_bg.wasm');
    await page.goto(url, { waitUntil: 'commit' });
    await page.getByRole('button', { name: /sign in/i }).click({ trial: true });
    const ready = await page.evaluate(() => performance.now());
    assert.equal((await bundle).headers()['content-encoding'], 'br');
    await page.waitForLoadState('networkidle');
    for (const asset of ['/app.css', '/sapid.css', '/startup.css', '/bootstrap.js',
      '/pkg/codmin.js', '/pkg/codmin_bg.wasm', '/config.json']) {
      assert.equal(requests.filter(name => name === asset).length, 1, asset);
    }
    assert(requests.length <= 14, JSON.stringify(requests));
    console.log(Math.round(ready), 'ms to actionable login, requests:', requests.length);
    return ready;
  } finally {
    await context.close();
  }
}

(async () => {
  const browser = await chromium.launch();
  try {
    const times = [];
    for (let i = 0; i < 3; i++) times.push(await sample(browser));
    const median = times.sort((a, b) => a - b)[1];
    assert(median <= 8_000, 'Cold startup median exceeded 8 s: ' + median);
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
