import { test, expect } from '@playwright/test';
import { setupLayout, layoutIds } from './layout-fixtures';

test('pin policy stays read-only and never renders opaque private material', async ({ page }) => {
  const errors = await setupLayout(page);
  const policyId = 'pin-policy-private-1234';
  const privateSentinel = 'PRIVATE-PIN-RESOURCE-MUST-NOT-RENDER';
  const writes: string[] = [];
  await page.route('**/_coland/self/policies**', route => {
    if (route.request().method() !== 'GET') {
      writes.push(route.request().method());
      return route.fulfill({ status: 500, json: { error: 'unexpected policy mutation' } });
    }
    return route.fulfill({ json: { policies: [{
      policy_id: policyId, owner: layoutIds.actor, scope: 'realm', subject_ref: layoutIds.realm,
      policy_kind: 'ak.profile.pinned_items.v1', active: true, updated_at: '2026-11-14T00:00:00.000Z',
      payload: { effect: 'allow', actions: ['ak.pin.add'], resource: { private_key: privateSentinel }, obligations: [] },
    }], next_cursor: null } });
  });
  await page.goto('/policy');
  const row = page.getByRole('row').filter({ has: page.getByRole('cell', { name: policyId, exact: true }) });
  await expect(row).toHaveCount(1);
  await expect(row).toContainText('Read-only');
  await expect(row.getByRole('button', { name: 'Delete', exact: true })).toHaveCount(0);
  await expect(row.getByRole('button', { name: 'Edit', exact: true })).toHaveCount(0);
  await row.getByRole('button', { name: 'View', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('pin policy summary standard surface unavailable; opaque resource is not inspected');
  await expect(dialog.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText(privateSentinel);
  expect(writes).toEqual([]);
  expect(errors).toEqual([]);
});

test('risk approval directs administrators to sign outside codmin', async ({ page }) => {
  const errors = await setupLayout(page);
  const writes: string[] = [];
  await page.route('**/_coauth/admin/accounts/*/risk-action**', route => {
    if (route.request().method() === 'GET') return route.fallback();
    writes.push(route.request().method());
    return route.fulfill({ status: 500, json: { error: 'unsigned approval must not be sent' } });
  });
  await page.goto(`/coauth/accounts/${layoutIds.account}`);
  const workflow = page.locator('.risk-workflow-summary');
  await expect(workflow).toContainText('proposed');
  await expect(workflow).toContainText('approve');
  await expect(workflow).toContainText('Approval requires a detached Ed25519 JWS');
  await expect(page.getByRole('button', { name: /approve last proposal/i })).toHaveCount(0);
  expect(writes).toEqual([]);
  expect(errors).toEqual([]);
});

test('policy keeps drafts and posts only supported fields', async ({ page }) => {
  const errors = await setupLayout(page);
  const writes: any[] = [];
  await page.route('**/_coland/self/policies', async route => {
    if (route.request().method() !== 'POST') return route.fallback();
    const body = route.request().postDataJSON();
    writes.push(body);
    return route.fulfill({ json: { policy_id: 'created-policy', owner: layoutIds.actor, scope: body.scope, subject_ref: body.subject_ref, policy_kind: body.policy_kind, payload: { effect: body.effect, actions: body.actions, resource: body.resource, obligations: body.obligations }, active: body.active, updated_at: '2026-11-14T00:00:00.000Z' } });
  });
  await page.goto('/policy');
  await expect(page.getByRole('checkbox', { name: 'Include inactive policies', exact: true })).not.toBeChecked();
  const create = page.locator('.admin-compact-action').filter({ has: page.getByRole('button', { name: 'Create', exact: true }).and(page.locator('[aria-expanded]')) });
  await create.getByRole('button', { name: 'Create', exact: true }).and(page.locator('[aria-expanded]')).click();
  const form = create.locator('.admin-action-form');
  await form.getByRole('textbox', { name: 'Policy kind', exact: true }).fill('access');
  await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click();
  const createTrigger = create.getByRole('button', { name: 'Create', exact: true }).and(page.locator('[aria-expanded]'));
  await expect(createTrigger).toBeFocused();
  await createTrigger.click();
  await expect(form.getByRole('textbox', { name: 'Policy kind', exact: true })).toHaveValue('access');
  const enabled = form.getByRole('checkbox', { name: 'Enabled', exact: true });
  await expect(enabled).toBeChecked();
  await enabled.uncheck();
  await expect(form.getByRole('spinbutton')).toHaveCount(0);
  const submit = form.getByRole('button', { name: 'Create', exact: true });
  await form.getByRole('textbox', { name: /^Effect / }).fill('deny');
  await form.getByRole('textbox', { name: 'Actions (JSON array)' }).fill('["media.upload"]');
  await expect(submit).toBeDisabled();
  await form.getByRole('checkbox', { name: 'I reviewed the scopes and subjects: * or an empty value matches all.', exact: true }).check();
  await form.getByRole('textbox', { name: 'Subject reference', exact: true }).fill(layoutIds.actor);
  await expect(submit).toBeDisabled();
  await expect(form.getByRole('checkbox', { name: 'I reviewed the scopes and subjects: * or an empty value matches all.', exact: true })).not.toBeChecked();
  await form.getByRole('checkbox', { name: 'I reviewed the scopes and subjects: * or an empty value matches all.', exact: true }).check();
  await expect(submit).toBeEnabled();
  await page.screenshot({ path: test.info().outputPath('policy-typed-desktop.png'), fullPage: true });
  await submit.click();
  await expect.poll(() => writes.length).toBe(1);
  await expect(form.locator('.action-message')).toContainText('Completed');
  expect(writes[0].active).toBe(false);
  expect(writes[0].resource).toEqual({});
  expect(writes[0].effect).toBe('deny');
  expect(writes[0].actions).toEqual(['media.upload']);
  expect(writes[0].subject_ref).toBe(layoutIds.actor);
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: test.info().outputPath('policy-typed-mobile.png'), fullPage: true });
  expect(errors).toEqual([]);
});

test('dangerous operation identifies its target, cancels without a write, and keeps failures actionable', async ({ page }) => {
  const errors = await setupLayout(page);
  let writes = 0;
  await page.route('**/_coauth/admin/accounts/*/devices/*/revoke', route => {
    writes++;
    return route.fulfill({ status: 503, contentType: 'application/problem+json', body: JSON.stringify({ type: 'about:blank', title: 'Temporarily unavailable', status: 503, detail: 'Please try again.' }) });
  });
  await page.goto(`/coauth/accounts/${layoutIds.account}/devices`);
  const trigger = page.getByRole('button', { name: 'Revoke', exact: true }).and(page.locator('[aria-expanded]')).first();
  await trigger.click();
  const form = page.locator('.admin-compact-action').filter({ has: trigger }).locator('.admin-action-form');
  await expect(form).toContainText(layoutIds.device);
  await expect(form).toContainText('What changes');
  const phrase = form.getByRole('textbox', { name: 'Confirmation phrase', exact: true });
  const reason = form.getByRole('textbox', { name: 'Reason / ticket', exact: true });
  await phrase.fill(layoutIds.device.slice(-4));
  await reason.fill('Operator requested device revocation.');
  await form.getByRole('button', { name: 'Cancel confirmation', exact: true }).click();
  await expect(phrase).toHaveValue('');
  await expect(reason).toHaveValue('');
  expect(writes).toBe(0);
  await phrase.fill(layoutIds.device.slice(-4));
  await reason.fill('Operator requested device revocation.');
  await form.getByRole('button', { name: 'Revoke', exact: true }).click();
  await expect(form.locator('.action-message')).toContainText('503');
  await expect(form.getByRole('button', { name: 'Revoke', exact: true })).toBeEnabled();
  await expect(reason).toHaveValue('Operator requested device revocation.');
  expect(writes).toBe(1);
  await page.screenshot({ path: test.info().outputPath('revoke-failure-desktop.png'), fullPage: true });
  expect(errors).toEqual([]);
});

test('navigation searches real destinations and exposes Realm controls only in context', async ({ page }) => {
  const errors = await setupLayout(page);
  await page.goto('/');
  const search = page.locator('input.navigation-search');
  await expect(page.locator('a[href^="/realms/_/"]')).toHaveCount(0);
  await expect(page.locator('.sidebar-nav-group')).toHaveCount(6);
  await search.fill('accounts');
  const destination = page.locator('a[href="/coauth/accounts"]');
  await expect(destination).toBeVisible();
  await destination.click();
  await expect(page.getByRole('heading', { name: 'coauth Accounts', exact: true })).toBeVisible();
  await page.goto(`/realms/${encodeURIComponent(layoutIds.realm)}`);
  await expect(page.locator(`.codmin-navigation a[href="/realms/${encodeURIComponent(layoutIds.realm)}/authority"]`)).toHaveCount(1);
  await page.getByRole('button', { name: 'Collapse navigation', exact: true }).click();
  await expect(page.locator('a[href="/coauth/accounts"]')).toBeVisible();
  await page.screenshot({ path: test.info().outputPath('grouped-navigation.png'), fullPage: true });
  expect(errors).toEqual([]);
});

test('account search keeps the result query and page during delayed and failed requests', async ({ page }) => {
  const errors = await setupLayout(page);
  let release: () => void = () => {};
  const gate = new Promise<void>(resolve => { release = resolve; });
  const requests: URL[] = [];
  let fail = true;
  await page.route('**/_coauth/admin/accounts?*', async route => {
    const url = new URL(route.request().url()); requests.push(url);
    const query = url.searchParams.get('filter[search]') || '';
    if (!query) return route.fallback();
    await gate;
    if (fail) return route.fulfill({ status: 503, json: { title: 'Search temporarily unavailable', status: 503, detail: 'Try again.' } });
    return route.fulfill({ json: { data: [{ type: 'accounts', id: layoutIds.account, attributes: { handle: 'query-match', display_name: 'Search match', status: 'active' }, links: { self: `/_coauth/admin/accounts/${layoutIds.account}` } }], links: { self: '/_coauth/admin/accounts', next: null }, meta: { count: 1 } } });
  });
  await page.goto('/coauth/accounts');
  await expect(page.getByText('Alice', { exact: true }).first()).toBeVisible();
  const input = page.locator('input.account-search');
  const count = requests.length;
  await input.fill('query-match');
  expect(requests.length).toBe(count);
  await page.getByRole('button', { name: 'Search', exact: true }).click();
  await expect(page.locator('.account-query-state')).toContainText('Previous');
  await expect(page.getByText('Alice', { exact: true }).first()).toBeVisible();
  await expect(input).toHaveValue('query-match');
  await input.focus();
  release();
  await expect(page.locator('.account-query-error')).toContainText('503');
  await expect(input).toBeFocused();
  await expect(page.locator('.account-query-state')).toContainText('all accounts');
  await expect(page.getByText('Alice', { exact: true }).first()).toBeVisible();
  fail = false;
  await page.getByRole('button', { name: 'Search', exact: true }).click();
  await expect(page.getByText('Search match', { exact: true })).toBeVisible();
  await expect(page.locator('.account-query-state')).toContainText('query-match');
  await expect(page.locator('.account-query-error')).toBeEmpty();
  await page.screenshot({ path: test.info().outputPath('search-result-attribution.png'), fullPage: true });
  expect(errors).toEqual([]);
});

test('the newest explicit search wins when an older response arrives late', async ({ page }) => {
  const errors = await setupLayout(page);
  let release: () => void = () => {};
  let finished: () => void = () => {};
  const gate = new Promise<void>(resolve => { release = resolve; });
  const oldFinished = new Promise<void>(resolve => { finished = resolve; });
  let oldStarted = false;
  await page.route('**/_coauth/admin/accounts?*', async route => {
    const query = new URL(route.request().url()).searchParams.get('filter[search]');
    if (!query) return route.fallback();
    if (query === 'old') { oldStarted = true; await gate; }
    try {
      await route.fulfill({ json: { data: [{ type: 'accounts', id: layoutIds.account, attributes: { handle: query, display_name: query === 'old' ? 'Old result' : 'Newest result', status: 'active' }, links: { self: `/_coauth/admin/accounts/${layoutIds.account}` } }], links: { self: '/_coauth/admin/accounts', next: null }, meta: { count: 1 } } });
    } finally { if (query === 'old') finished(); }
  });
  await page.goto('/coauth/accounts');
  const input = page.locator('input.account-search');
  await expect(page.getByText('Alice', { exact: true }).first()).toBeVisible();
  await input.fill('old');
  await page.getByRole('button', { name: 'Search', exact: true }).click();
  await expect.poll(() => oldStarted).toBe(true);
  await input.fill('new');
  await page.getByRole('button', { name: 'Search', exact: true }).click();
  await expect(page.getByText('Newest result', { exact: true })).toBeVisible();
  release();
  await oldFinished;
  await expect(page.getByText('Old result', { exact: true })).toHaveCount(0);
  await expect(page.locator('.account-query-state')).toContainText('new');
  expect(errors).toEqual([]);
});

test('preference changes safely cancel with hidden form drafts and reload only after confirmation', async ({ page }) => {
  const errors = await setupLayout(page);
  await page.goto('/policy');
  const trigger = page.getByRole('button', { name: 'Create', exact: true }).and(page.locator('[aria-expanded]'));
  await trigger.click();
  await page.getByRole('textbox', { name: 'Policy kind', exact: true }).fill('Retain this admin draft');
  await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click();
  const original = await page.evaluate(() => localStorage.getItem('theme'));
  await page.locator('.theme-toggle').click();
  const confirmation = page.getByRole('alertdialog');
  await expect(confirmation).toBeVisible();
  await expect(confirmation.getByRole('button', { name: 'Keep editing', exact: true })).toBeFocused();
  await page.keyboard.press('Escape');
  expect(await page.evaluate(() => localStorage.getItem('theme'))).toBe(original);
  await trigger.click();
  await expect(page.getByRole('textbox', { name: 'Policy kind', exact: true })).toHaveValue('Retain this admin draft');
  await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click();
  await page.locator('.theme-toggle').click();
  await confirmation.getByRole('button', { name: 'Discard input and apply', exact: true }).click();
  await expect(page.locator('.codmin-shell')).toBeVisible();
  await expect.poll(() => page.evaluate(() => localStorage.getItem('theme'))).not.toBe(original);
  await trigger.click();
  await expect(page.getByRole('textbox', { name: 'Policy kind', exact: true })).toHaveValue('');
  await page.screenshot({ path: test.info().outputPath('confirmed-theme-reload.png'), fullPage: true });
  expect(errors).toEqual([]);
});

for (const dark of [false, true]) {
test(`entity summaries retain complete copyable diagnostics and explain unavailable facts from ${dark ? 'dark' : 'light'} theme`, async ({ page, context }) => {
  const errors = await setupLayout(page, { dark });
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const cases = [
    { url: `/coauth/accounts/${layoutIds.account}`, marker: 'account', expected: layoutIds.account },
    { url: `/realms/${encodeURIComponent(layoutIds.realm)}`, marker: 'realm', expected: layoutIds.realm },
    { url: `/federation/${encodeURIComponent(layoutIds.operation)}`, marker: 'federation', expected: layoutIds.operation },
  ];
  let writes = 0;
  page.on('request', request => { if (/\/_coland\/admin|\/_coauth\/admin/.test(request.url()) && request.method() !== 'GET') writes++; });
  for (const item of cases) {
    await page.goto(item.url);
    await expect(page.getByText('Current state summary', { exact: true })).toBeVisible();
    if (item.marker === 'account') {
      await expect(page.getByText('DID bindings', { exact: true }).first()).toBeVisible();
      await expect(page.getByText(/does not report sessions/)).toBeVisible();
      await expect(page.getByRole('link', { name: 'View OAuth sessions', exact: true })).toHaveAttribute('href', '/coauth/oauth2-sessions');
    }
    if (item.marker === 'realm') {
      await expect(page.getByText(/does not report the governing Station/)).toBeVisible();
      await expect(page.getByText(/Read-only: governance/)).toBeVisible();
      await expect(page.getByText(/\{realm_id\}/)).toHaveCount(0);
    }
    if (item.marker === 'federation') await expect(page.getByText(/not a peer health report/)).toBeVisible();
    const trigger = page.getByRole('button', { name: 'Technical details: complete JSON', exact: true });
    await expect(trigger).toHaveAttribute('aria-expanded', 'false');
    await trigger.click();
    const json = page.getByRole('textbox', { name: 'Complete technical JSON', exact: true });
    await expect(json).toHaveValue(new RegExp(item.expected.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
    const data = JSON.parse(await json.inputValue());
    await page.getByRole('button', { name: 'Copy complete JSON', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Copied', exact: true })).toBeVisible();
    expect(JSON.parse(await page.evaluate(() => navigator.clipboard.readText()))).toEqual(data);
    await trigger.click();await trigger.click();expect(JSON.parse(await json.inputValue())).toEqual(data);
    await trigger.click();
    await page.screenshot({ path: test.info().outputPath(`${item.marker}-summary-desktop.png`), fullPage: true });
    await page.setViewportSize({ width: 390, height: 844 });
    const wasDark = await page.locator('html').evaluate(element => element.classList.contains('dark'));
    await page.locator('.theme-toggle').click();
    await expect.poll(() => page.locator('html').evaluate(element => element.classList.contains('dark'))).toBe(!wasDark);
    await expect(page.getByText('Current state summary', { exact: true })).toBeVisible();
    await page.evaluate(() => { for (const element of document.querySelectorAll('*')) element.scrollTop = 0; });
    await expect(page.getByText('Current state summary', { exact: true })).toBeInViewport();
    const colors = await page.locator('.text-muted-foreground, .page-description').evaluateAll(elements => elements.filter(element => element.getBoundingClientRect().height > 0).map(element => {
      let parent: Element | null = element;
      let background = 'rgba(0, 0, 0, 0)';
      while (parent) {
        background = getComputedStyle(parent).backgroundColor;
        if (background !== 'rgba(0, 0, 0, 0)') break;
        parent = parent.parentElement;
      }
      const color = getComputedStyle(element).color;
      const luminance = (value: string) => {
        const channels = value.match(/[\d.]+/g)!.slice(0, 3).map(Number).map(channel => {
          const normalized = channel / 255;
          return normalized <= 0.04045 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4;
        });
        return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
      };
      const foregroundLuminance = luminance(color), backgroundLuminance = luminance(background);
      return { text: element.textContent, color, background, contrast: (Math.max(foregroundLuminance, backgroundLuminance) + 0.05) / (Math.min(foregroundLuminance, backgroundLuminance) + 0.05) };
    }));
    expect(colors.length).toBeGreaterThan(0);
    for (const color of colors) expect(color.contrast, JSON.stringify(color)).toBeGreaterThanOrEqual(4.5);
    await test.info().attach(`${item.marker}-mobile-colors`, { body: JSON.stringify(colors, null, 2), contentType: 'application/json' });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.screenshot({ path: test.info().outputPath(`${item.marker}-summary-mobile.png`), fullPage: true });
    await page.setViewportSize({ width: 1280, height: 720 });
  }
  expect(writes).toBe(0);expect(errors).toEqual([]);
});
}

test('unavailable entity diagnostics show the actual request failure', async ({ page }) => {
  const errors = await setupLayout(page);
  await page.route('**/_coland/admin/realms/*', route => route.fulfill({ status: 503, contentType: 'application/problem+json', body: JSON.stringify({ type: 'about:blank', title: 'Unavailable', status: 503, detail: 'The governing service is unavailable.' }) }));
  await page.goto(`/realms/${encodeURIComponent(layoutIds.realm)}`);
  await expect(page.getByText(/HTTP 503/)).toBeVisible();
  await expect(page.getByText('Current state summary', { exact: true })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Technical details: complete JSON', exact: true })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('policy cursors stop cycles, reset on filters and mount editors on demand', async ({ page }) => {
  const errors = await setupLayout(page);
  const queries: URLSearchParams[] = [];
  await page.route('**/_coland/self/policies**', route => {
    const query = new URL(route.request().url()).searchParams;
    queries.push(query);
    const id = query.has('cursor') ? 'second-policy' : 'first-policy';
    return route.fulfill({ json: { policies: [{
      policy_id: id, owner: layoutIds.actor, scope: '*', subject_ref: '*', policy_kind: 'access',
      active: true, updated_at: '2026-11-14T00:00:00.000Z',
      payload: { effect: 'allow', actions: ['media.upload'], resource: {}, obligations: [] },
    }], next_cursor: 'opaque:next' } });
  });
  await page.goto('/policy');
  await expect(page.getByRole('cell', { name: 'first-policy' })).toBeVisible();
  await expect(page.locator('.admin-compact-action .admin-action-form')).toHaveCount(0);
  const next = page.getByRole('button', { name: 'Next', exact: true });
  await next.click();
  await expect(page.getByRole('cell', { name: 'second-policy' })).toBeVisible();
  expect(queries.at(-1)?.get('cursor')).toBe('opaque:next');
  await expect(next).toBeDisabled();
  await page.getByRole('checkbox', { name: 'Include inactive policies' }).check();
  await page.getByRole('button', { name: 'Apply policy filters' }).click();
  await expect(page.getByRole('cell', { name: 'first-policy' })).toBeVisible();
  expect(queries.at(-1)?.has('cursor')).toBe(false);
  expect(queries.at(-1)?.get('include_inactive')).toBe('true');
  await expect(page.getByRole('button', { name: 'Previous', exact: true })).toBeDisabled();
  expect(errors).toEqual([]);
});

test('space search is sent upstream and direct hierarchy navigation never scans the collection', async ({ page }) => {
  const errors = await setupLayout(page);
  const calls: URL[] = [];
  page.on('request', request => {
    const url = new URL(request.url());
    if (url.pathname.startsWith('/_coland/admin/spaces')) calls.push(url);
  });
  await page.goto('/spaces');
  await expect(page.getByText('Engineering workspace', { exact: true })).toBeVisible();
  await page.getByRole('textbox', { name: 'Search by Space id or name' }).fill('  Release  ');
  await page.getByRole('button', { name: 'Apply filters' }).click();
  await expect.poll(() => calls.at(-1)?.searchParams.get('search')).toBe('Release');
  await expect(page.getByText('Engineering workspace', { exact: true })).toHaveCount(0);
  await expect(page.getByText('Release archive', { exact: true })).toBeVisible();
  calls.length = 0;
  await page.goto('/spaces/' + encodeURIComponent(layoutIds.space));
  await expect(page.locator('.hierarchy-child')).toContainText('Release archive');
  expect(calls.map(call => decodeURIComponent(call.pathname))).toEqual(['/_coland/admin/spaces/' + layoutIds.space]);
  expect(errors).toEqual([]);
});

test('federation detail uses one exact lookup at any position and distinguishes storage errors', async ({ page }) => {
  await setupLayout(page);
  const id = (position: number) => '0199a3a6-8000-7000-8000-' + position.toString().padStart(12, '0');
  const requests: string[] = [];
  let unavailable = false;
  let wrongId = false;
  await page.route('**/_coland/admin/federation**', route => {
    const query = new URL(route.request().url()).searchParams;
    const selected = query.get('operation_id');
    requests.push(route.request().method() + ' ' + query.toString());
    if (unavailable) return route.fulfill({ status: 503, body: 'Federation storage unavailable' });
    const data = selected && selected <= id(10000) ? [{
      kind: 'federation_operation', operation_id: wrongId ? id(5000) : selected, realm_id: layoutIds.realm,
      operation_kind: 'create', canonical_kind: 'ak.message.create', strand_id: null, track: null,
      digest: null, created_at: '2026-10-12T08:30:00.000Z',
    }] : [];
    return route.fulfill({ json: { data, total: data.length, next_cursor: null } });
  });
  for (const position of [1, 5000, 5001, 10000, 10001]) {
    await page.goto('/federation/' + id(position));
    if (position === 10001) await expect(page.getByText(/Federation operation not found/).first()).toBeVisible();
    else {
      await expect(page.getByText('Current state summary', { exact: true })).toBeVisible();
      await expect(page.getByText(id(position), { exact: true }).first()).toBeVisible();
    }
    expect(requests.splice(0)).toEqual(['GET operation_id=' + id(position)]);
  }
  unavailable = true;
  await page.goto('/federation/' + id(5001));
  await expect(page.getByRole('button', { name: 'Retry', exact: true })).toBeVisible();
  await expect(page.getByText(/Federation operation not found/)).toHaveCount(0);
  expect(requests.splice(0)).toEqual(['GET operation_id=' + id(5001)]);
  unavailable = false;
  wrongId = true;
  await page.getByRole('button', { name: 'Retry', exact: true }).click();
  await expect(page.getByText(/Invalid federation operation detail response/).first()).toBeVisible();
  expect(requests.splice(0)).toEqual(['GET operation_id=' + id(5001)]);
  wrongId = false;
  await page.getByRole('button', { name: 'Retry', exact: true }).click();
  await expect(page.getByText('Current state summary', { exact: true })).toBeVisible();
  expect(requests).toEqual(['GET operation_id=' + id(5001)]);
});

test('federation search filters the whole collection before pagination', async ({ page }) => {
  const errors = await setupLayout(page);
  const queries: URLSearchParams[] = [];
  page.on('request', request => {
    const url = new URL(request.url());
    if (url.pathname === '/_coland/admin/federation') queries.push(url.searchParams);
  });
  await page.goto('/federation');
  await expect(page.getByText('Total: 2', { exact: true })).toBeVisible();
  await expect(page.getByText(layoutIds.secondOperation, { exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await expect(page.getByText(layoutIds.secondOperation, { exact: true })).toBeVisible();
  expect(queries.at(-1)?.get('cursor')).toBe('1');
  await page.getByRole('textbox', { name: 'Search by operation or realm ID' }).fill('  ' + layoutIds.realm + '  ');
  await page.getByRole('button', { name: 'Apply filters' }).click();
  await expect(page.getByText('Total: 1', { exact: true })).toBeVisible();
  expect(queries.at(-1)?.get('search')).toBe(layoutIds.realm);
  expect(queries.at(-1)?.has('cursor')).toBe(false);
  await expect(page.getByText(layoutIds.operation, { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Previous', exact: true })).toBeDisabled();
  expect(errors).toEqual([]);
});
