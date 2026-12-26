import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'settings',
  kind: 'section',
  title: 'sample-settings',
  icon: 'settings',
  routes: ['/'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/actions/{command}', methods: ['POST'] },
  ],
};
