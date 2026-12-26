/**
 * The address of the page (MG-REQ-1442.2): after `#`, the section and its route, or a stable
 * reference, so that a link opens the same screen for another person.
 */
import { formatRoute, matches, parseRoute, type Route } from '../messages/route';
import { parseReference } from '../messages/reference';
import type { Manifest, Piece } from './manifest';

export interface Address {
  /** The section. */
  readonly piece: string;
  readonly route: Route;
  /** The reference of what a panel beside the section shows. */
  readonly panel: string;
}

const PANEL = 'panel';

/** Writes an address, which starts with `#`. */
export function formatAddress({ piece, route, panel }: Address): string {
  const filters = panel === '' ? route.filters : { ...route.filters, [PANEL]: panel };
  return `#/${piece}${formatRoute({ ...route, filters }).replace(/^\/(?=\?|$)/, '')}`;
}

/** Reads an address. One that is not of a section has none. */
export function parseAddress(text: string): Address | undefined {
  const [, piece, rest = ''] = /^#\/([a-z][a-z0-9_]*)((?:[/?].*)?)$/s.exec(text) ?? [];
  if (piece === undefined) return undefined;
  const route = parseRoute(rest);
  const { [PANEL]: panel = '', ...filters } = route.filters;
  return { piece, route: { ...route, filters }, panel };
}

/** The sections, in the order of the navigation. */
export const sections = (manifest: Manifest | undefined): readonly Piece[] =>
  (manifest?.pieces ?? []).filter((piece) => piece.kind === 'section');

/** Whether `address` is of a screen that the manifest has. */
export const exists = (manifest: Manifest, { piece, route }: Address): boolean =>
  sections(manifest).some(
    ({ id, routes = [] }) => id === piece && routes.some((one) => matches(one, route.path)),
  );

/** Where a reference leads: a section and its path, or a panel, whose path is of its own. */
export function follow(
  manifest: Manifest,
  reference: string,
): { readonly piece: Piece; readonly path: string } | undefined {
  const { module, kind, id, version = '' } = parseReference(reference) ?? {};
  const to = manifest.references?.find((one) => module === manifest.module && one.kind === kind);
  const piece = manifest.pieces.find((one) => one.id === to?.piece);
  if (to === undefined || piece === undefined || id === undefined) return undefined;
  return { piece, path: to.route.replace('{id}', id).replace('{version}', version) };
}

/**
 * The token of the first address (MG-REQ-1431.1). An address of a screen starts with `/` and a
 * reference has `:`, which a token never has.
 */
export const tokenOf = (hash: string): string | undefined =>
  /^#([A-Za-z0-9_=-]{16,})$/.exec(hash)?.[1];
