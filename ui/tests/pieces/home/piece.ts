import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'home',
  kind: 'section',
  title: 'sample-home',
  icon: 'heart-pulse',
  routes: ['/'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/status', methods: ['GET'], query: ['env', 'at'] },
  ],
};
