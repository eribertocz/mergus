import { css, html, nothing, type TemplateResult } from 'lit';
import { customElement, property, state } from 'lit/decorators.js';
import { base, MgElement } from './base';
import type { IconName } from './icons';
import './icon';

export interface Branch {
  readonly value: string;
  readonly label: string;
  readonly icon?: IconName;
  readonly children?: readonly Branch[];
}

/** Things inside things, such as the folders of the stored tables. */
@customElement('mg-tree')
export class Tree extends MgElement {
  static override styles = [
    base,
    css`
      ul {
        margin: 0;
        padding: 0;
        list-style: none;
      }
      ul ul {
        padding-inline-start: var(--space-24);
      }
      .row {
        display: flex;
        align-items: center;
        gap: var(--space-8);
        min-block-size: max(var(--mg-row), var(--mg-control));
        padding-inline: var(--space-8);
        border-radius: var(--radius-control);
        cursor: pointer;
      }
      .row:hover {
        background: var(--color-surface-dimmed);
      }
      .row:active {
        transform: scale(0.995);
      }
      li {
        outline: none;
      }
      li:focus-visible > .row {
        outline: var(--stroke-focus) solid var(--color-focus);
      }
      li[aria-selected='true'] > .row {
        background: var(--color-selection);
        font-weight: 500;
      }
      .turn {
        transition: transform var(--duration-touch) var(--easing-move);
      }
      li[aria-expanded='true'] > .row > .turn {
        transform: rotate(90deg);
      }
      .leaf {
        inline-size: var(--icon-16);
      }
    `,
  ];

  @property() label = '';
  @property() value = '';
  @property({ attribute: false }) branches: readonly Branch[] = [];
  /** The values of the open branches. */
  @property({ attribute: false }) opened: ReadonlySet<string> = new Set();
  @state() private at = '';

  #turn(value: string, open: boolean): void {
    const opened = new Set(this.opened);
    if (open) opened.add(value);
    else opened.delete(value);
    this.opened = opened;
  }

  #choose(branch: Branch): void {
    this.at = branch.value;
    if (branch.children !== undefined) {
      this.#turn(branch.value, !this.opened.has(branch.value));
      return;
    }
    this.value = branch.value;
    this.changed(branch.value);
  }

  #items(): HTMLElement[] {
    return [...this.renderRoot.querySelectorAll<HTMLElement>('li')];
  }

  #key(event: KeyboardEvent, branch: Branch): void {
    const items = this.#items();
    const here = event.currentTarget as HTMLElement;
    const index = items.indexOf(here);
    const open = this.opened.has(branch.value);
    let to: HTMLElement | null | undefined;
    if (event.key === 'ArrowDown') to = items[index + 1];
    else if (event.key === 'ArrowUp') to = items[index - 1];
    else if (event.key === 'Home') to = items[0];
    else if (event.key === 'End') to = items.at(-1);
    else if (event.key === 'ArrowRight' && branch.children !== undefined) {
      if (open) to = items[index + 1];
      else this.#turn(branch.value, true);
    } else if (event.key === 'ArrowLeft') {
      if (open) this.#turn(branch.value, false);
      else to = here.parentElement?.closest('li');
    } else if (event.key === 'Enter' || event.key === ' ') this.#choose(branch);
    else return;
    event.preventDefault();
    event.stopPropagation();
    if (to == null) return;
    this.at = to.dataset['value'] ?? '';
    to.focus();
  }

  #level(branches: readonly Branch[], first: string): TemplateResult[] {
    return branches.map((branch) => {
      const parent = branch.children !== undefined;
      const open = parent && this.opened.has(branch.value);
      return html`<li
        role="treeitem"
        data-value=${branch.value}
        tabindex=${branch.value === first ? 0 : -1}
        aria-expanded=${parent ? (String(open) as 'true') : nothing}
        aria-selected=${branch.value === this.value ? 'true' : 'false'}
        @keydown=${(event: KeyboardEvent) => {
          this.#key(event, branch);
        }}
      >
        <div
          class="row"
          @click=${() => {
            this.#choose(branch);
          }}
        >
          ${
            parent
              ? html`<mg-icon class="turn" name="chevron-right"></mg-icon>`
              : html`<span class="leaf"></span>`
          }
          ${branch.icon === undefined ? nothing : html`<mg-icon name=${branch.icon}></mg-icon>`}
          <span>${branch.label}</span>
        </div>
        ${
          open
            ? html`<ul role="group">
                ${this.#level(branch.children ?? [], first)}
              </ul>`
            : nothing
        }
      </li>`;
    });
  }

  override render() {
    const first = this.at === '' ? (this.branches[0]?.value ?? '') : this.at;
    return html`<ul role="tree" aria-label=${this.label}>
      ${this.#level(this.branches, first)}
    </ul>`;
  }
}
