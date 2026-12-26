import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'incidents',
  kind: 'section',
  title: 'sample-incidents',
  icon: 'triangle-exclamation-point',
  routes: ['/', '/{incident}'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/incidents', methods: ['GET'], query: ['env', 'at'] },
  ],
  references: { incident: '/{id}' },
};
