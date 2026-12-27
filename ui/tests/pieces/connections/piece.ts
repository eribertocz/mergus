import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'connections',
  kind: 'section',
  title: 'sample-connections',
  icon: 'plug',
  routes: ['/', '/{source}'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/connections', methods: ['GET'], query: ['env', 'at'] },
  ],
  references: { source: '/{id}' },
};
