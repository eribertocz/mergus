import { FluentBundle, FluentResource } from '@fluent/bundle';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import type { Plugin } from 'vite';
import type { Action, Told } from '../src/frame/manifest.ts';

const require = createRequire(import.meta.url);
const root = new URL('../', import.meta.url);
const read = (path: string): Buffer => readFileSync(new URL(path, root));

/** The typefaces of MG-REQ-1427, each with the file of its letters of Latin languages. */
const FACES = [
  ['Inter', 'inter', '100 900'],
  ['Space Grotesk', 'space-grotesk', '300 700'],
  ['JetBrains Mono', 'jetbrains-mono', '100 800'],
] as const;
const SUBSETS = [
  ['latin-ext', 'U+0100-02BA, U+1E00-1E9F, U+20A0-20AB, U+20AD-20C0'],
  ['latin', 'U+0000-00FF, U+0131, U+0152-0153, U+02BB-02DC, U+2000-206F, U+20AC, U+2122, U+2212'],
] as const;

interface Served {
  readonly name: string;
  readonly bytes: Buffer | string;
  readonly type: string;
}

/** A name that carries the hash of the content (MG-REQ-1436.3). */
function hashed(stem: string, extension: string, bytes: Buffer): string {
  const hash = createHash('sha256').update(bytes).digest('hex').slice(0, 10);
  return `${stem}-${hash}.${extension}`;
}

/**
 * What the host serves under `_host/`: the typefaces and `fonts.css`, whose name is part of the
 * contract of the host (MG-REQ-1439.5), so it is the one name without a hash besides the page.
 */
function hostFiles(): Served[] {
  const files: Served[] = [];
  let style = '';
  for (const [family, name, weight] of FACES) {
    for (const [subset, range] of SUBSETS) {
      const from = `@fontsource-variable/${name}/files/${name}-${subset}-wght-normal.woff2`;
      const bytes = readFileSync(require.resolve(from));
      const file = hashed(`${name}-${subset}`, 'woff2', bytes);
      files.push({ name: `_host/${file}`, bytes, type: 'font/woff2' });
      style +=
        `@font-face{font-family:"${family}";font-weight:${weight};font-display:swap;` +
        `src:url("./${file}") format("woff2");unicode-range:${range}}\n`;
    }
  }
  return [...files, { name: '_host/fonts.css', bytes: style, type: 'text/css' }];
}

/** The languages of the message files. */
export const LANGUAGES = ['en', 'es'] as const;

/** Reads the texts of the message files `names` of `ui`, by key and in each language. */
export function texts(names: readonly string[]): (key: string) => readonly Told[] {
  const bundles = LANGUAGES.map((language) => {
    const bundle = new FluentBundle(language, { useIsolating: false });
    for (const name of names) {
      const source = read(`../locales/${language}/ui/${name}.ftl`).toString('utf8');
      bundle.addResource(new FluentResource(source));
    }
    return { language, bundle };
  });
  return (key) =>
    bundles.map(({ language, bundle }) => {
      const value = bundle.getMessage(key)?.value;
      if (value == null) throw new Error(`the texts of ${language} have no ${key}`);
      return { language, text: bundle.formatPattern(value) };
    });
}

/** What a browser that is too old shows, in each language. */
function unsupported(): string {
  const text = texts(['components']);
  const more = text('unsupported-text');
  return text('unsupported-title')
    .map(
      ({ language, text: title }, index) =>
        `<section lang="${language}"><h1>${title}</h1><p>${more[index]?.text ?? ''}</p></section>`,
    )
    .join('');
}

/** Adds to the page and the build what no module imports. */
export function host(): Plugin {
  const script = read('src/support.js');
  const support = hashed('assets/support', 'js', script);
  const files = [...hostFiles(), { name: support, bytes: script, type: 'text/javascript' }];
  return {
    name: 'mergus-host',
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const file = files.find((one) => request.url === `/${one.name}`);
        if (file === undefined) {
          next();
          return;
        }
        response.setHeader('Content-Type', file.type);
        response.end(file.bytes);
      });
    },
    generateBundle() {
      for (const { name, bytes } of files) {
        this.emitFile({ type: 'asset', fileName: name, source: bytes });
      }
    },
    transformIndexHtml(html) {
      return {
        html: html.replace(/<!-- The build writes here[^]*?-->/, unsupported()),
        tags: [{ tag: 'script', attrs: { src: `./${support}` }, injectTo: 'head' }],
      };
    },
  };
}

/** The module `virtual:mergus-actions`: what the search of the frame finds to do. */
export function actions(all: readonly Action[]): Plugin {
  const name = 'virtual:mergus-actions';
  return {
    name: 'mergus-actions',
    resolveId: (source) => (source === name ? `\0${name}` : undefined),
    load: (source) =>
      source === `\0${name}` ? `export const actions = ${JSON.stringify(all)};` : undefined,
  };
}

/** The policy the pages work under (MG-REQ-1406): nothing from outside, and no inline code. */
export const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; " +
  "connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
