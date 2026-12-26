import type { Definition } from '../../../src/piece/definition';

export const piece: Definition = {
  id: 'runs',
  kind: 'section',
  title: 'sample-runs',
  icon: 'chart-gantt',
  routes: ['/', '/{run}'],
  asks: [
    { template: '/project', methods: ['GET'] },
    { template: '/runs', methods: ['GET'], query: ['env', 'at', 'state'] },
    { template: '/runs/{run}', methods: ['GET'], query: ['env', 'at'] },
    { template: '/events', methods: ['GET'], query: ['after'], stream: true },
    { template: '/actions/{command}', methods: ['POST'] },
  ],
  references: { run: '/{id}' },
  actions: [{ title: 'sample-run-now', route: '/?do=run', permission: 'operate' }],
};
