import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'table_detail',
  kind: 'side_panel',
  title: 'sample-orders',
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/tables/{ref}', methods: ['GET'], query: ['env', 'at'] },
  ],
  references: { raw: '/raw/{id}', gold: '/gold/{id}' },
};
