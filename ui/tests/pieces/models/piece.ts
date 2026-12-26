import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'models',
  kind: 'section',
  title: 'sample-models',
  icon: 'boxes',
  routes: ['/'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/models', methods: ['GET'], query: ['env', 'at'] },
  ],
};
