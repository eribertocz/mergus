// Classic and in ES5, so that a browser of any age runs it. The page shows that the browser is
// too old until this file finds what the last versions of every supported browser have, and
// again when a script of the page cannot be read.
(function () {
  var root = document.documentElement;
  var known =
    'noModule' in document.createElement('script') &&
    'showPopover' in root &&
    'CSS' in window &&
    CSS.supports('color', 'color-mix(in srgb, red, blue)') &&
    CSS.supports('transition-behavior', 'allow-discrete') &&
    CSS.supports('selector(:has(a))');
  if (known) root.classList.add('supported');
  window.addEventListener('error', function (event) {
    if (event.error instanceof SyntaxError) root.classList.remove('supported');
  });
})();
