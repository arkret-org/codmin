import { expect, test, type Page } from '@playwright/test';
import { layoutIds, setupLayout } from './layout-fixtures';

const id = layoutIds.account;
const account = (key = id) => '/coauth/accounts/' + key;
const api = '/_coauth/admin/accounts/';
const bridge = '/_coauth/admin/bridge/describe';
const manifest = '/_coauth/account/integration/describe';
const action = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const history = (page: Page) => action(page, 'Risk Action Transition History');
const service = (page: Page) => action(page, 'Service Integration Manifest');

function requests(page: Page) {
  const paths: string[] = [];
  page.on('request', request => {
    const path = new URL(request.url()).pathname;
    if (path.startsWith('/_coauth/')) paths.push(path);
  });
  return paths;
}

function gate() {
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  return { pending, release };
}

test('account profile loads alongside bindings and risk and survives a real history timeout', async ({ page }) => {
  test.setTimeout(85_000);
  const errors = await setupLayout(page);
  const paths = requests(page);
  const profile = gate();
  const stalled = gate();
  await page.route('**' + api + id, async route => {
    await profile.pending;
    await route.fallback();
  });
  await page.route('**/risk-action/history', async route => {
    await stalled.pending;
    await route.abort();
  }, { times: 1 });

  await page.goto(account());
  await expect.poll(() => paths.slice().sort()).toEqual([api + id, api + id + '/dids', api + id + '/risk-action/current']);
  await expect(page.locator('.account-display-name')).toHaveCount(0);
  profile.release();
  await expect(page.locator('.account-display-name')).toHaveText('Alice');
  await expect(page.locator('.risk-workflow-summary')).toContainText('proposed');
  await expect(page.locator('.record-title').and(page.getByText('did:web:alice.example', { exact: true }))).toBeVisible();
  expect(paths.slice().sort()).toEqual([api + id, api + id + '/dids', api + id + '/risk-action/current']);
  await history(page).click();
  await expect.poll(() => paths.includes(api + id + '/risk-action/history')).toBe(true);
  await action(page, 'Claims').click();
  await expect(page.getByText('alice@example.org', { exact: true })).toBeVisible();
  await expect(page.locator('.risk-workflow-summary')).toContainText('Approval requires a detached Ed25519 JWS');
  await expect(action(page, 'Approve last proposal')).toHaveCount(0);
  try {
    await expect(page.locator('.resource-error')).toContainText('request timed out', { timeout: 38_000 });
  } finally { stalled.release(); }
  await expect(page.locator('.account-display-name')).toHaveText('Alice');
  await expect(page.locator('.record-title').and(page.getByText('did:web:alice.example', { exact: true }))).toBeVisible();
  await action(page, 'Retry').click();
  await expect(page.locator('.risk-history-entry')).toContainText('SEC-2048');
  expect(paths.filter(path => path === api + id)).toHaveLength(1);
  expect(errors).toEqual([]);
});

test('account writes require a matching account and explicit writable state', async ({ page }) => {
  const errors = await setupLayout(page);
  const state = gate();
  const writes: string[] = [];
  page.on('request', req => { if (req.method() !== 'GET') writes.push(req.url()); });
  let attempt = 0;
  await page.route('**/risk-action/current', async route => {
    attempt++;
    await state.pending;
    const owner = attempt === 1 ? layoutIds.secondAccount : id;
    const attributes = {
      account_id: owner, lifecycle_state: 'idle', allowed_next_transitions: ['proposal_requested'],
    };
    await route.fulfill({ json: { data: {
      type: 'account-risk-action-current', id: owner, attributes, links: { self: route.request().url() },
    }, links: { self: route.request().url() } } });
  });
  await page.route('**/accounts/*/dids', route => route.fulfill({ json: {
    data: [{ account_id: id, did: 'did:web:readonly.example', state: 'active', active: true }],
    meta: { supports_write_operations: false },
  } }));
  await page.route('**/accounts/*/claims', route => route.fulfill({ json: {
    data: [{ id: 'claim-1', account_id: id, claim_kind: 'email', value: 'pending@example.org' }],
  } }));
  await page.goto(account());
  await expect(page.locator('.account-display-name')).toHaveText('Alice');
  await expect(page.getByText('did:web:readonly.example', { exact: true })).toBeVisible();
  await action(page, 'Claims').click();
  await expect(page.getByText('pending@example.org', { exact: true })).toBeVisible();
  await expect(action(page, 'Remove')).toHaveCount(0);
  await expect(action(page, 'Revoke')).toHaveCount(0);
  await expect(action(page, 'Queue lock proposal')).toHaveCount(0);
  state.release();
  await expect(page.locator('.resource-error')).toContainText('does not match');
  await expect(action(page, 'Queue lock proposal')).toHaveCount(0);
  await action(page, 'Retry').click();
  await expect(action(page, 'Queue lock proposal')).toBeVisible();
  expect(writes).toEqual([]);
  expect(errors).toEqual([]);
});

test('account history is retired on refresh or navigation to another account', async ({ page }) => {
  const errors = await setupLayout(page);
  const old = gate();
  const paths = requests(page);
  await page.route('**/risk-action/history', async route => {
    await old.pending;
    await route.fallback();
  }, { times: 1 });
  await page.goto(account());
  await history(page).click();
  await expect.poll(() => paths.includes(api + id + '/risk-action/history')).toBe(true);
  await action(page, 'Refresh').click();
  await expect.poll(() => paths.filter(path => path === api + id).length).toBe(2);
  await expect(history(page)).toHaveAttribute('aria-expanded', 'false');
  old.release();
  await expect(page.locator('.risk-workflow-summary')).toContainText('proposed');
  await expect(page.locator('.risk-history-entry')).toHaveCount(0);

  const previous = gate();
  await page.route('**/risk-action/history', async route => {
    await previous.pending;
    await route.fallback();
  }, { times: 1 });
  await history(page).click();
  await expect.poll(() => paths.filter(path => path.endsWith('/history')).length).toBe(2);
  await page.goto(account(layoutIds.secondAccount));
  await expect(page.locator('.account-display-name')).toHaveText('Bob');
  previous.release();
  await expect(page.locator('.risk-workflow-summary')).toContainText('proposed');
  await expect(page.locator('main')).not.toContainText('SEC-2048');
  await expect(page.locator('main')).not.toContainText(id);
  expect(errors).toEqual([]);
});

test('ten account visits skip service descriptions and repeated disclosure reuses both', async ({ page }) => {
  test.setTimeout(100_000);
  const errors = await setupLayout(page);
  const paths = requests(page);
  const counts = () => [bridge, manifest].map(path => paths.filter(p => p === path).length);
  for (let i = 0; i < 10; i++) {
    const key = id.slice(0, -1) + i;
    await page.goto(account(key));
    await expect(page.getByText(key, { exact: true }).first()).toBeVisible();
    await expect(page.locator('.risk-workflow-summary')).toContainText('proposed');
    await expect(page.locator('.record-title').and(page.getByText('did:web:alice.example', { exact: true }))).toBeVisible();
  }
  console.log('10 accounts, [bridge, manifest]', counts(), 'account GETs', paths.length);
  expect(counts()).toEqual([0, 0]);
  expect(paths).toHaveLength(30);
  const trigger = service(page);
  await trigger.click();
  await expect(page.getByText('arkret.rest.integration_manifest.v1', { exact: true })).toBeVisible();
  const contract = page.getByText('arkret.rest.coauth_admin_bridge.v1', { exact: true });
  await expect(contract).toBeVisible();
  await trigger.click();
  await expect(contract).toBeHidden();
  await trigger.click();
  await expect(contract).toBeVisible();
  console.log('opened twice, [bridge, manifest]', counts());
  expect(counts()).toEqual([1, 1]);
  expect(errors).toEqual([]);
});

test('a failed bridge lookup retries without replacing the manifest or account', async ({ page }) => {
  const errors = await setupLayout(page);
  const paths = requests(page);
  await page.route('**' + bridge, route => route.fulfill({
    status: 503, json: { errors: [{ title: 'Bridge unavailable' }] },
  }), { times: 1 });
  await page.goto(account());
  await service(page).click();
  await expect(page.locator('.resource-error')).toContainText('Bridge unavailable');
  await expect(page.getByText('arkret.rest.integration_manifest.v1', { exact: true })).toBeVisible();
  await expect(page.locator('.account-display-name')).toHaveText('Alice');
  await action(page, 'Retry').click();
  await expect(page.getByText('arkret.rest.coauth_admin_bridge.v1', { exact: true })).toBeVisible();
  expect(paths.filter(path => path === bridge)).toHaveLength(2);
  expect(paths.filter(path => path === manifest)).toHaveLength(1);
  expect(paths.filter(path => path === api + id)).toHaveLength(1);
  expect(errors).toEqual([]);
});

test('changing administrator or login generation retires descriptions and rechecks permissions', async ({ page, context }) => {
  const errors = await setupLayout(page);
  const paths = requests(page);
  const other = await context.newPage();
  await other.route('**/same-origin', route => route.fulfill({ contentType: 'text/html', body: 'Session owner' }));
  await other.goto('/same-origin');
  await page.bringToFront();
  let operator = layoutIds.actor;
  let granted = true;
  await page.route('**/_coland/admin/viewer', route => route.fulfill({ json: {
    principal_id: operator, state: 'active', devices: [], server_administrator_enabled: granted,
  } }));
  const changeSession = async (key: string, value: string) => {
    await Promise.all([
      page.waitForEvent('domcontentloaded', { timeout: 25_000 }),
      other.evaluate(([k, v]) => localStorage.setItem(k, JSON.stringify(v)), [key, value]),
    ]);
  };
  await page.goto(account());
  await service(page).click();
  await expect(page.getByText('arkret.rest.integration_manifest.v1', { exact: true })).toBeVisible();
  const pending = gate();
  await page.route('**/risk-action/history', async route => {
    await pending.pending;
    await route.fallback();
  });
  await history(page).click();
  await expect.poll(() => paths.includes(api + id + '/risk-action/history')).toBe(true);
  await page.locator('.coauth-inline-record').filter({ hasText: 'did:web:alice.example' })
    .locator('button[aria-expanded]').click();
  await page.getByRole('textbox', { name: 'Confirmation phrase' }).fill('mple');
  operator = layoutIds.secondActor;
  await changeSession('user_id', operator);
  await expect(service(page)).toHaveAttribute('aria-expanded', 'false');
  pending.release();
  await expect(page.locator('.risk-history-entry')).toHaveCount(0);
  await service(page).click();
  await expect(page.getByText('arkret.rest.coauth_admin_bridge.v1', { exact: true })).toBeVisible();
  expect(paths.filter(path => path === bridge)).toHaveLength(2);
  expect(paths.filter(path => path === manifest)).toHaveLength(2);
  granted = false;
  await changeSession('token_expires_at_ms', String(Date.now() + 600_000));
  await expect(page.getByText(/server administrator privileges/)).toBeVisible();
  await expect(page.locator('.account-display-name')).toHaveCount(0);
  await expect(service(page)).toHaveCount(0);
  expect(paths.filter(path => path === api + id)).toHaveLength(2);
  expect(errors).toEqual([]);
});
