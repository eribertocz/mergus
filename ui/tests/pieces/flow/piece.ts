import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'flow',
  kind: 'section',
  title: 'sample-flow',
  icon: 'workflow',
  routes: ['/', '/model/{model}', '/column/{column}'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/models', methods: ['GET'], query: ['env', 'at'] },
  ],
  references: { model: '/model/{id}', column: '/column/{id}' },
};
