/** The actions of the sections that the search finds, which the build writes (`scripts/plugins.ts`). */
declare module 'virtual:mergus-actions' {
  export const actions: readonly import('./manifest').Action[];
}
