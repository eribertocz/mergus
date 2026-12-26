import { configs as lit } from 'eslint-plugin-lit';
import typescript from 'typescript-eslint';

/** A section imports shared code and never another section (MG-REQ-1435). */
const sections = {
  meta: { type: 'problem', schema: [], messages: { other: 'A section never imports another.' } },
  create(context) {
    const own = /src\/sections\/([^/]+)\//.exec(context.filename.replaceAll('\\', '/'))?.[1];
    const check = (node) => {
      const from = node.source?.value;
      if (typeof from !== 'string') return;
      const path = new URL(from, `file://${context.filename.replaceAll('\\', '/')}`).pathname;
      const other = /src\/sections\/([^/]+)/.exec(path)?.[1];
      const shared =
        own === undefined && !/src\/(components|text|tokens|api)\//.test(context.filename);
      if (other !== undefined && other !== own && !shared)
        context.report({ node, messageId: 'other' });
    };
    return {
      ImportDeclaration: check,
      ExportNamedDeclaration: check,
      ExportAllDeclaration: check,
      ImportExpression: check,
    };
  },
};

export default typescript.config(
  { ignores: ['dist', 'dist-samples', 'reports', 'test-results', 'src/api', 'contracts'] },
  ...typescript.configs.strictTypeChecked,
  lit['flat/recommended'],
  {
    languageOptions: {
      parserOptions: {
        projectService: { allowDefaultProject: ['eslint.config.js'] },
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: { mergus: { rules: { sections } } },
    rules: {
      'mergus/sections': 'error',
      'no-console': 'error',
      '@typescript-eslint/restrict-template-expressions': ['error', { allowNumber: true }],
    },
  },
  { files: ['eslint.config.js'], ...typescript.configs.disableTypeChecked },
);
