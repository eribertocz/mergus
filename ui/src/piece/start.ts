/** The start of a piece: what each one does before it draws, once. */
import { css } from 'lit';
import { setFormats } from '../text/formats';
import { LANGUAGES, setLanguage } from '../text/messages';
import { apply } from '../tokens/tokens';
import { connect, type Host } from './host';

/** An element that a piece draws, with the host it talks to. */
export type Screen = HTMLElement & { host: Host; updateComplete: Promise<unknown> };

const page = css`
  body {
    margin: 0;
    background: var(--color-surface-sunken);
  }
`;
/** The least time between two heights: a window that changes of size gives one in each frame. */
const REST = 100;

/** Tells the host the height of a panel, which has that of its content. */
function measure(host: Host, element: Element): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  new ResizeObserver(() => {
    timer ??= setTimeout(() => {
      timer = undefined;
      host.size(element.getBoundingClientRect().height);
    }, REST);
  }).observe(element);
}

/** Opens the piece: `screen` makes its element, which fills the frame or, in a `panel`, its width. */
export async function startPiece(screen: () => Screen, panel = false): Promise<void> {
  const host = await connect();
  const { start } = host;
  const root = document.documentElement;
  if (page.styleSheet !== undefined) document.adoptedStyleSheets = [page.styleSheet];
  apply(root, start);
  host.on('look', (look) => {
    apply(root, { ...look, fonts: start.fonts });
  });
  const language = LANGUAGES.find((one) => one === start.language.split('-')[0]) ?? 'en';
  setLanguage(language);
  root.lang = language;
  setFormats({ locale: start.formats });
  // MG-REQ-1441.1: a combination of keys that the piece does not use may be one of its host.
  window.addEventListener('keydown', (event) => {
    const { key, ctrlKey, altKey, metaKey, defaultPrevented } = event;
    if (defaultPrevented || !(ctrlKey || altKey || metaKey)) return;
    if (['Control', 'Alt', 'Meta', 'Shift', 'AltGraph'].includes(key)) return;
    // The browser has uses of its own for this one, and here it is the search of the host.
    if (key.toLowerCase() === 'k' && !altKey) event.preventDefault();
    host.key(event);
  });
  const element = screen();
  element.host = host;
  document.body.append(element);
  if (panel) measure(host, element);
  await element.updateComplete;
  host.ready();
}
