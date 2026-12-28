import { test, expect } from '@playwright/test';
import { capability, layoutIds, setupLayout } from './layout-fixtures';

const account = capability(layoutIds.realm, layoutIds.actor).value.subject;
const foreign = { ...account, account_id: { ...account.account_id, station_id: 'ak:did_core:web:foreign.example' } };
const service = { kind: 'service', service_id: layoutIds.actor };
const condition = { kind: 'condition', required_claims: [{ claim_kind: 'membership' }] };
const rowsBySubject = [account, foreign, service, condition, account].map((subject, index) => {
  const row = capability(layoutIds.realm, layoutIds.actor, index === 2 || index === 4);
  const digest = Buffer.concat([Buffer.from([1]), Buffer.alloc(32, 0x80 + index)]).toString('base64url');
  row.selector.grant_id = 'ak:grant:' + digest;
  if (index === 4) row.value.status = 'relinquished';
  return { ...row, value: { ...row.value, subject } };
});

async function prepare(page: import('@playwright/test').Page, deny = false) {
  const requests: URL[] = [];
  await setupLayout(page);
  await page.route('**/_coland/admin/capabilities*', async route => {
    const url = new URL(route.request().url()); requests.push(url);
    if (deny) {
      await route.fulfill({status: 403, json: {
        type: 'https://arkret.org/problems/capability_denied', title: 'Denied', status: 403,
        detail: 'Station operator permission denied', recovery_class: 'fail_terminal_no_retry'
      }}); return;
    }
    let rows = [...rowsBySubject];
    const actor = url.searchParams.get('filter[subject_actor_id]');
    if (actor) {
      const target = JSON.parse(actor);
      rows = rows.filter(({ value: { subject } }) =>
        'account_id' in subject
          ? target.kind === 'account' && subject.account_id.principal_id === target.account_id.principal_id &&
            subject.account_id.station_id === target.account_id.station_id
          : 'service_id' in subject && target.kind === 'service' && subject.service_id === target.service_id);
    }
    const realm = url.searchParams.get('filter[realm_id]');
    if (realm) rows = rows.filter(row => row.value.realm_id === realm);
    const state = url.searchParams.get('filter[state]');
    if (state && state !== 'all') rows = rows.filter(row => row.value.status === state);
    const total = rows.length;
    const cursor = url.searchParams.get('cursor');
    if (cursor) rows = rows.slice(rows.findIndex(row => row.selector.grant_id === cursor) + 1);
    const hasMore = rows.length > 2;
    rows = rows.slice(0, 2);
    await route.fulfill({json: {capabilities: rows, total, has_more: hasMore,
      next_cursor: hasMore ? rows.at(-1)!.selector.grant_id : null, filters: Object.fromEntries([...url.searchParams].filter(([key]) => key.startsWith("filter[")).map(([key,value]) => [key.slice(7,-1),value]))}});
  });
  return {requests};
}

test(`/capabilities: accepted current rows, cursor and complete account filtering`, async ({page}) => {
  const state = await prepare(page);
  await page.goto('/capabilities');
  await expect(page.locator('.list-toolbar .filter-fields')).toBeVisible();
  await expect(page.locator('table tbody tr')).toHaveCount(2);
  const first = await page.locator('table tbody tr').first().textContent();
  const next = page.getByRole('button', {name: /next|下一页|下一步/i});
  await next.click();
  await expect.poll(() => state.requests.some(url => url.searchParams.has('cursor'))).toBe(true);
  await expect(page.locator('table tbody tr').first()).not.toHaveText(first || '');
  await page.getByRole("textbox", { name: "Complete subject ActorId JSON (optional)", exact: true }).fill(JSON.stringify(account));
  await page.getByRole('button', {name: /apply filters|应用筛选/i}).click();
  await expect.poll(() => state.requests.some(url => !!url.searchParams.get('filter[subject_actor_id]'))).toBe(true);
  const applied = state.requests.at(-1)!;
  expect(JSON.parse(applied.searchParams.get('filter[subject_actor_id]')!)).toEqual(account);
  expect(applied.searchParams.has('cursor')).toBe(false);
  await expect(page.locator('table tbody')).toContainText('Relinquished');
  await expect(page.locator('table tbody')).not.toContainText(foreign.account_id.station_id);
  const count = state.requests.length;
  await page.getByRole("textbox", { name: "Complete subject ActorId JSON (optional)", exact: true }).fill('ak:did_core:web:holder.example');
  await page.getByRole('button', {name: /apply filters|应用筛选/i}).click();
  await expect(page.getByText(/complete Account or Service ActorId/i)).toBeVisible();
  expect(state.requests.length).toBe(count);
});

test('operator denial stays visible on the capabilities page', async ({page}) => {
  await prepare(page, true);
  await page.goto('/capabilities');
  await expect(page.getByText(/operator permission denied|capability denied/i)).toBeVisible();
  await expect(page.locator('table')).toHaveCount(0);
});

test('Service, condition and terminal rows remain distinct; an empty Realm never falls back', async ({page}) => {
  const state = await prepare(page);
  await page.goto('/capabilities');
  await expect(page.locator('table tbody tr')).toHaveCount(2);
  const apply = page.getByRole('button', {name: /apply filters|应用筛选/i});
  await page.getByRole("textbox", { name: "Status", exact: true }).fill('relinquished');
  await apply.click();
  await expect(page.locator('table tbody tr')).toHaveCount(1);
  await expect(page.locator('table tbody')).toContainText('Relinquished');
  await page.getByRole("textbox", { name: "Complete subject ActorId JSON (optional)", exact: true }).fill(JSON.stringify(service));
  await page.getByRole("textbox", { name: "Realm ID (optional)", exact: true }).fill(layoutIds.realm);
  await page.getByRole("textbox", { name: "Status", exact: true }).fill('revoked');
  await apply.click();
  await expect(page.locator('table tbody')).toContainText(service.service_id);
  await expect(page.locator('table tbody')).toContainText('Revoked');
  expect(JSON.parse(state.requests.at(-1)!.searchParams.get('filter[subject_actor_id]')!))
    .toEqual(service);
  await page.getByRole("textbox", { name: "Complete subject ActorId JSON (optional)", exact: true }).fill('');
  await page.getByRole("textbox", { name: "Status", exact: true }).fill('active');
  await apply.click();
  await expect(page.locator('table tbody tr')).toHaveCount(2);
  await page.getByRole('button', {name: /next|下一页|下一步/i}).click();
  await expect(page.locator('table tbody')).toContainText('required_claims');
  await expect(page.locator('table tbody')).toContainText('membership');
  const realm = layoutIds.realm;
  const emptyRealm = realm.slice(0, -4) + 'AAAA';
  await page.getByRole("textbox", { name: "Realm ID (optional)", exact: true }).fill(emptyRealm);
  await apply.click();
  await expect.poll(() => state.requests.at(-1)?.searchParams.get('filter[realm_id]')).toBe(emptyRealm);
  await expect(page.locator('table tbody')).toContainText(/no capabilities/i);
  expect(state.requests.at(-1)!.searchParams.has('cursor')).toBe(false);
});
