import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'map',
  kind: 'section',
  title: 'sample-map',
  icon: 'map',
  routes: ['/', '/model/{model}', '/column/{column}'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/models', methods: ['GET'], query: ['env', 'at'] },
  ],
  references: { model: '/model/{id}', column: '/column/{id}' },
};
