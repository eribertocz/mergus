import { noChange } from 'lit';
import { Directive, directive, type ElementPart, type PartInfo, PartType } from 'lit/directive.js';

class Place extends Directive {
  constructor(part: PartInfo) {
    super(part);
    if (part.type !== PartType.ELEMENT) throw new Error('`place` goes on an element.');
  }

  override render(styles: Readonly<Record<string, string>>): unknown {
    return styles;
  }

  override update(part: ElementPart, [styles]: Parameters<this['render']>): typeof noChange {
    const { style } = part.element as HTMLElement;
    for (const [name, value] of Object.entries(styles)) style.setProperty(name, value);
    return noChange;
  }
}

/**
 * Sets styles that data decides, such as the place of a row. `styleMap` of Lit writes them
 * first as an attribute, which the policy of the pages refuses.
 */
export const place = directive(Place);
