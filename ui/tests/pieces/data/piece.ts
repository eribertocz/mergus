import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'data',
  kind: 'section',
  title: 'sample-stored-data',
  icon: 'table-2',
  routes: ['/'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/tables', methods: ['GET'], query: ['env', 'at'] },
  ],
};
