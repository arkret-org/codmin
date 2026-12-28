import { expect, test } from '@playwright/test';
import { layoutIds, setupLayout } from './layout-fixtures';

test('keyboard users can scroll the audit table to later columns', async ({ page }) => {
  await setupLayout(page);
  await page.setViewportSize({ width: 600, height: 800 });
  await page.goto('/coauth/audit-log');
  const main = page.getByRole('main');
  const scroll = main.locator('.admin-table-scroll');
  await expect(scroll.getByRole('table')).toBeVisible();
  await expect.poll(() => scroll.evaluate(node => node.scrollWidth > node.clientWidth)).toBe(true);
  await main.getByRole('button', { name: 'Reset', exact: true }).focus();
  await page.keyboard.press('Tab');
  await expect(scroll).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => scroll.evaluate(node => node.scrollLeft)).toBeGreaterThan(0);
  await page.keyboard.press('Tab');
  await expect(scroll).not.toBeFocused();
});

test('audit pages keep the last page, reset filters and isolate late responses', async ({ page }) => {
  const errors = await setupLayout(page);
  const rows = Array.from({ length: 51 }, (_, index) => ({
    id: 'audit-' + (951 - index),
    admin_user_id: index % 2 ? layoutIds.account : layoutIds.secondAccount,
    operation: 'user.update',
    resource_kind: 'account',
    resource_id: layoutIds.account,
    created_at: '2026-10-25T02:15:00.001Z',
    signature_status: 'verified',
  }));
  const offsets = new Map([['', 0], ['cursor+/=one', 25], ['cursor+/=two', 50]]);
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  let delayed = false;
  let returned = false;
  let visits = 0;
  await page.route('**/_coauth/admin/audit-feed**', async route => {
    const query = new URL(route.request().url()).searchParams;
    const actor = query.get('admin_user_id');
    const cursor = query.get('cursor') ?? '';
    expect(query.get('limit')).toBe('25');
    if (actor) {
      expect(cursor).toBe('');
      if (actor === 'invalid') {
        return route.fulfill({
          status: 400, json: { errors: [{ title: 'admin_user_id must be a valid ULID' }] },
        });
      }
      expect(actor).toBe(layoutIds.account);
      return route.fulfill({ json: { data: rows.filter(row => row.admin_user_id === actor) } });
    }
    const offset = offsets.get(cursor);
    expect(offset).toBeDefined();
    const isLate = offset === 25 && ++visits === 2;
    if (isLate) {
      delayed = true;
      await held;
    }
    await route.fulfill({ json: {
      data: rows.slice(offset!, offset! + 25),
      next_cursor: offset === 0 ? 'cursor+/=one' : offset === 25 ? 'cursor+/=two' : undefined,
    } });
    if (isLate) returned = true;
  });

  await page.goto('/coauth/audit-log');
  const main = page.getByRole('main');
  const pager = main.locator('.table-pagination');
  const next = pager.getByRole('button', { name: 'Next', exact: true });
  const ids = main.locator('.table-id').filter({ hasText: /^audit-/ });
  const seen: string[] = [];
  for (const [index, range] of ['1–25', '26–50', '51–51'].entries()) {
    await expect(pager).toContainText(range);
    seen.push(...await ids.allTextContents());
    if (index < 2) await next.click();
  }
  expect(seen).toEqual(rows.map(row => row.id));
  await expect(pager).toContainText('last page');
  await expect(next).toBeDisabled();

  await pager.getByRole('button', { name: 'Previous', exact: true }).click();
  await expect.poll(() => delayed).toBe(true);
  const actor = main.getByRole('textbox', { name: 'Actor', exact: true });
  const apply = main.getByRole('button', { name: 'Apply', exact: true });
  await actor.fill(layoutIds.account);
  await apply.click();
  await expect(pager).toContainText('1–25');
  await expect(pager).toContainText('last page');
  release();
  await expect.poll(() => returned).toBe(true);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await expect(ids).toHaveText(rows.filter(row => row.admin_user_id === layoutIds.account).map(row => row.id));
  await actor.fill('invalid');
  await apply.click();
  await expect(main.locator('.resource-error')).toContainText('admin_user_id must be a valid ULID');
  await expect(actor).toHaveValue('invalid');
  await expect(ids).toHaveCount(0);
  await main.getByRole('button', { name: 'Reset', exact: true }).click();
  await expect(actor).toHaveValue('');
  await expect(pager).toContainText('1–25');
  expect(errors).toEqual([]);
});
