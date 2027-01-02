import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Check, ChevronDown } from 'lucide-react';
import type { DropdownOption } from '../data';

type Variant = 'default' | 'preset' | 'field' | 'small';
type Direction = 'auto' | 'down' | 'up';

interface DropdownProps {
  value: string;
  options: DropdownOption[];
  onChange: (value: string) => void;
  ariaLabel: string;
  variant?: Variant;
  direction?: Direction;
  disabled?: boolean;
  className?: string;
}

export function Dropdown({
  value,
  options,
  onChange,
  ariaLabel,
  variant = 'default',
  direction = 'auto',
  disabled = false,
  className = '',
}: DropdownProps) {
  const [open, setOpen] = useState(false);
  const [openUp, setOpenUp] = useState(direction === 'up');
  const [active, setActive] = useState(() =>
    Math.max(
      0,
      options.findIndex((option) => option.value === value),
    ),
  );
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const selected = options.find((option) => option.value === value) ?? options[0];

  useEffect(() => {
    if (!open) return;

    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const node = listRef.current?.querySelector<HTMLElement>('[data-active="true"]');
    node?.scrollIntoView({ block: 'nearest' });
  }, [open, active]);

  const commit = (option: DropdownOption) => {
    onChange(option.value);
    setOpen(false);
  };

  const openList = () => {
    if (disabled) return;
    if (!open) {
      if (direction === 'up') {
        setOpenUp(true);
      } else if (direction === 'down') {
        setOpenUp(false);
      } else if (rootRef.current) {
        const rect = rootRef.current.getBoundingClientRect();
        const below = window.innerHeight - rect.bottom;
        const above = rect.top;
        setOpenUp(below < 260 && above > below);
      }
    }
    setActive(Math.max(0, options.findIndex((option) => option.value === value)));
    setOpen((current) => !current);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;

    if (event.key === 'Escape') {
      setOpen(false);
      return;
    }

    if (!open) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        openList();
      }
      return;
    }

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActive((current) => Math.min(options.length - 1, current + 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActive((current) => Math.max(0, current - 1));
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      commit(options[active]);
    } else if (event.key === 'Tab') {
      setOpen(false);
    }
  };

  const showImage = variant === 'preset' || variant === 'field';

  return (
    <div
      ref={rootRef}
      className={`dd dd-${variant}${open ? ' is-open' : ''}${disabled ? ' is-disabled' : ''} ${className}`}
    >
      <button
        type="button"
        className={`dd-trigger dd-trigger-${variant}`}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        disabled={disabled}
        onClick={openList}
        onKeyDown={onKeyDown}
      >
        {showImage && selected.image && (
          <span className={`dd-thumb dd-thumb-${variant}`}>
            <img src={selected.image} alt="" draggable={false} />
          </span>
        )}
        <span className="dd-copy">
          <span className="dd-label">{selected.label}</span>
          {variant === 'preset' && selected.description && (
            <span className="dd-desc">{selected.description}</span>
          )}
        </span>
        {variant !== 'preset' && variant !== 'small' && selected.hint && (
          <span className="dd-hint">{selected.hint}</span>
        )}
        <ChevronDown size={15} className="dd-chevron" aria-hidden="true" />
      </button>

      {open && (
        <div
          ref={listRef}
          className={`dd-menu dd-menu-${variant}${openUp ? ' dd-menu-up' : ''}`}
          role="listbox"
          aria-label={ariaLabel}
        >
          {options.map((option, index) => {
            const isSelected = option.value === value;
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                aria-selected={isSelected}
                data-active={index === active}
                className={`dd-option dd-option-${variant}${isSelected ? ' is-selected' : ''}${
                  index === active ? ' is-active' : ''
                }`}
                onPointerEnter={() => setActive(index)}
                onClick={() => commit(option)}
              >
                {showImage && option.image && (
                  <span className={`dd-thumb dd-thumb-${variant}`}>
                    <img src={option.image} alt="" draggable={false} />
                  </span>
                )}
                <span className="dd-copy">
                  <span className="dd-label">{option.label}</span>
                  {variant !== 'small' && option.description && (
                    <span className="dd-desc">{option.description}</span>
                  )}
                </span>
                {isSelected && <Check size={14} className="dd-check" aria-hidden="true" />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
