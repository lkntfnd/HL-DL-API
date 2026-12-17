// Runs before the stylesheets so the first paint already has the saved theme.
// src/lib/theme/boot.ts checks the value against the theme list once the app loads.
(function () {
  try {
    var prefs = JSON.parse(window.localStorage.getItem('hldl.prefs') || '{}');
    var id = prefs && prefs.theme;
    if (typeof id === 'string' && /^[a-z]{1,24}$/.test(id)) {
      document.documentElement.setAttribute('data-theme', id);
      var light = ['paper', 'daylight'].indexOf(id) !== -1;
      var meta = document.querySelector('meta[name="color-scheme"]');
      if (meta) meta.setAttribute('content', light ? 'light' : 'dark');
    }
  } catch (e) {
    // Storage blocked or unreadable: the default theme applies.
  }
})();
