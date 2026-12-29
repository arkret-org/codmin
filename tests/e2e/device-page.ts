import { expect, type Page } from '@playwright/test';

// Resolve the exact device before exposing any destructive test action.
export async function findDevice(page: Page, baseURL: string, account: string, device: string) {
  const suffix = `/accounts/${encodeURIComponent(account)}/devices`;
  const seen = new Set<string>();
  let cursor: string | null = null;
  for (;;) {
    const pending = page.waitForResponse(response => {
      const url = new URL(response.url());
      return response.request().method() === 'GET' && url.pathname === '/_coauth/admin' + suffix
        && url.searchParams.get('cursor') === cursor;
    });
    if (cursor === null) await page.goto(baseURL + '/coauth' + suffix);
    else await page.getByRole('button', { name: /^(Next|下一页)$/ }).click();
    const response = await pending;
    expect(response.status()).toBe(200);
    const result = await response.json();
    if (result.data.some((item: { id: string; account_id: string }) =>
      item.id === device && item.account_id === account)) {
      const row = page.getByRole('row').filter({ has: page.getByText(device, { exact: true }) });
      await expect(row).toHaveCount(1);
      await expect(row.getByRole('cell').first()).toHaveText(device);
      return row;
    }
    const next = result.next_cursor;
    if (!next || seen.has(next)) throw new Error('Target device missing or cursor repeated');
    seen.add(next);
    cursor = next;
  }
}
