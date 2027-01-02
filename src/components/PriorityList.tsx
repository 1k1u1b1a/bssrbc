import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from 'react';
import { GripVertical } from 'lucide-react';
import { movePriority, setPriority, type Priorities } from '../priorities';

interface Item {
  id: string;
  name: string;
}

interface Props<T extends Item> {
  items: T[];
  scores: Priorities;
  onChange: (scores: Priorities) => void;
  children: (item: T) => ReactNode;
  dimmed?: (item: T) => boolean;
  pinned?: (item: T) => boolean;
  suffix?: string;
}

function ScoreInput({ label, value, commit }: {
  label: string;
  value: number;
  commit: (value: number) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <input
      type="text"
      inputMode="numeric"
      aria-label={label}
      className="control control-mono priority-input"
      value={draft ?? value}
      onFocus={(event) => event.target.select()}
      onChange={(event) => setDraft(event.target.value.replace(/\D/g, '').slice(0, 3))}
      onBlur={() => {
        if (draft) commit(Math.min(100, Number(draft)));
        setDraft(null);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') setDraft(null);
      }}
    />
  );
}

interface Drag {
  id: string;
  pointer: number;
  start: number;
  y: number;
  scroll: number;
}

export function PriorityList<T extends Item>({
  items, scores, onChange, children, dimmed, pinned, suffix = 'priority',
}: Props<T>) {
  const sorted = [...items].sort((a, b) => {
    const pinDiff = Number(Boolean(pinned?.(b))) - Number(Boolean(pinned?.(a)));
    return pinDiff !== 0 ? pinDiff : scores[b.id] - scores[a.id];
  });
  const list = useRef<HTMLDivElement>(null);
  const drag = useRef<Drag | null>(null);
  const frame = useRef(0);
  const [preview, setPreview] = useState<{
    id: string; offset: number; target: string; after: boolean;
  } | null>(null);

  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  function cancel() {
    cancelAnimationFrame(frame.current);
    drag.current = null;
    setPreview(null);
  }

  function destination(active: Drag) {
    const container = list.current!;
    const y = active.y - container.getBoundingClientRect().top + container.scrollTop;
    const rows = Array.from(container.children) as HTMLElement[];
    const row = rows.find((el) => y < el.offsetTop + el.offsetHeight + 3) ?? rows[rows.length - 1];
    const middle = row.offsetTop + row.offsetHeight / 2;
    return {
      id: active.id,
      offset: active.y - active.start + container.scrollTop - active.scroll,
      target: row.dataset.id!,
      after: Math.abs(y - middle) < 3 ? active.y > active.start : y > middle,
    };
  }

  function updateDrag() {
    const active = drag.current;
    const container = list.current;
    if (!active || !container) return;
    const { top, bottom } = container.getBoundingClientRect();
    const edge = Math.min(0, active.y - top - 28) + Math.max(0, active.y - bottom + 28);
    const previous = container.scrollTop;
    container.scrollTop += Math.max(-12, Math.min(12, edge / 2));
    setPreview(destination(active));
    if (previous !== container.scrollTop) frame.current = requestAnimationFrame(updateDrag);
  }

  function finish(event: PointerEvent<HTMLButtonElement>) {
    const active = drag.current;
    if (!active || event.pointerId !== active.pointer) return;
    const { id, target, after } = destination({ ...active, y: event.clientY });
    cancel();
    if (id !== target) onChange(movePriority(scores, id, target, after));
  }

  return (
    <div className="priority-list" ref={list}>
      {sorted.map((item, index) => {
        const { id, name } = item;
        const moving = preview?.id === id;
        const marker = preview?.target === id && !moving ? (preview.after ? 'after' : 'before') : undefined;
        return (
          <div
            key={id}
            data-id={id}
            data-drop={marker}
            className={`priority-row${dimmed?.(item) ? ' is-skip' : ''}${moving ? ' is-moving' : ''}`}
            style={moving ? { transform: `translateY(${preview.offset}px)` } : undefined}
          >
            <button
              type="button"
              className="priority-handle"
              aria-label={`Move ${name}`}
              title="Drag to reorder or use the up and down arrow keys"
              onPointerDown={(event) => {
                if (event.button !== 0 || !event.isPrimary) return;
                event.currentTarget.setPointerCapture(event.pointerId);
                drag.current = {
                  id, pointer: event.pointerId, start: event.clientY, y: event.clientY,
                  scroll: list.current!.scrollTop,
                };
              }}
              onPointerMove={(event) => {
                if (drag.current?.pointer !== event.pointerId) return;
                drag.current.y = event.clientY;
                cancelAnimationFrame(frame.current);
                frame.current = requestAnimationFrame(updateDrag);
              }}
              onPointerUp={finish}
              onLostPointerCapture={cancel}
              onPointerCancel={cancel}
              onKeyDown={(event) => {
                if (event.key === 'Escape') cancel();
                if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
                event.preventDefault();
                const down = event.key === 'ArrowDown';
                const target = sorted[index + (down ? 1 : -1)];
                if (!target || drag.current) return;
                const handle = event.currentTarget;
                onChange(movePriority(scores, id, target.id, down));
                requestAnimationFrame(() => {
                  handle.focus({ preventScroll: true });
                  handle.scrollIntoView({ block: 'nearest' });
                });
              }}
            >
              <GripVertical size={17} aria-hidden="true" />
            </button>
            {children(item)}
            <ScoreInput
              label={`${name} ${suffix}`}
              value={scores[id]}
              commit={(value) => onChange(setPriority(scores, id, value))}
            />
          </div>
        );
      })}
    </div>
  );
}
