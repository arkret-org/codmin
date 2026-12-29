const startup = document.getElementById('arkret-startup');
const retry = document.getElementById('arkret-startup-retry');
retry?.addEventListener('click', () => window.location.reload());

try {
  // Dynamic import also catches module download failures before WASM initialization.
  const fingerprint = new URL(import.meta.url).search;
  const { default: init } = await import('/pkg/codmin.js' + fingerprint);
  await init({ module_or_path: '/pkg/codmin_bg.wasm' + fingerprint });
  startup?.remove();
} catch (error) {
  console.error('Arkret Admin could not start', error);
  if (startup) {
    startup.setAttribute('role', 'alert');
    startup.setAttribute('aria-busy', 'false');
    document.getElementById('arkret-startup-message').textContent =
      'Arkret Admin could not start. Check your connection and reload to try again.';
    startup.querySelector('.startup-spinner').hidden = true;
    retry.hidden = false;
  }
}
