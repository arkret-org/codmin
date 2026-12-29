const { mkdirSync } = require('node:fs');
const { resolve } = require('node:path');
const { spawnSync } = require('node:child_process');

const cwd = resolve(__dirname, '../artifacts/lighthouse/ci');
mkdirSync(cwd, { recursive: true });
const result = spawnSync(process.execPath, [
  require.resolve('@lhci/cli/src/cli.js'), 'autorun',
  '--config=' + resolve(__dirname, '../lighthouserc.json'), ...process.argv.slice(2),
], { cwd, stdio: 'inherit' });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
