// Builds the UI into `dist/`: the page of the mini-host, then the pieces and their manifest
// (MG-REQ-1436, MG-REQ-1440). With `--samples` it builds `dist-samples/`, for the tests alone: the
// same page with the example pieces of `tests/pieces/`, and the catalog of components.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { build, type InlineConfig, type Rolldown } from 'vite';
import { checks } from './checks.ts';
import { actionsOf, definitions, manifest, page } from './pieces.ts';
import { actions, host } from './plugins.ts';
import config from '../vite.config.ts';

const root = fileURLToPath(new URL('../', import.meta.url));
const { values } = parseArgs({
  options: { samples: { type: 'boolean', default: false }, out: { type: 'string' } },
});
const out = resolve(root, values.out ?? (values.samples ? 'dist-samples' : 'dist'));
const folder = values.samples ? 'tests/pieces' : 'src/sections';
const pieces = await definitions(folder);

const shared: InlineConfig = { root, configFile: false, base: './', logLevel: 'warn' };
await build({
  ...shared,
  plugins: [host(), checks(), actions(actionsOf(pieces))],
  build: {
    ...config.build,
    outDir: out,
    emptyOutDir: true,
    rolldownOptions: {
      input: ['index.html', ...(values.samples ? ['catalog.html'] : [])].map((name) =>
        join(root, name),
      ),
    },
  },
});

// Without a section there is nothing to describe: the contract asks for one piece at least.
if (pieces.length > 0) {
  const files = join(out, 'pieces');
  const built = (await build({
    ...shared,
    plugins: [checks()],
    build: {
      ...config.build,
      outDir: files,
      modulePreload: false,
      rolldownOptions: {
        input: Object.fromEntries(pieces.map(({ id }) => [id, join(root, folder, id, 'main.ts')])),
        output: {
          entryFileNames: '[name]/[name]-[hash].js',
          chunkFileNames: 'shared/[name]-[hash].js',
          assetFileNames: 'shared/[name]-[hash][extname]',
        },
      },
    },
  })) as Rolldown.RolldownOutput;
  const chunks = new Map(
    built.output.filter((one) => one.type === 'chunk').map((one) => [one.fileName, one]),
  );
  for (const { id } of pieces) {
    mkdirSync(join(files, id), { recursive: true });
    writeFileSync(join(files, id, 'index.html'), page(id, chunks));
  }
  const written = manifest(pieces, files, chunks);
  writeFileSync(join(out, 'ceyx.ui_manifest.json'), JSON.stringify(written));
}
