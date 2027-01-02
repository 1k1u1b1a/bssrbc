import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Copy, FolderOpen, Search, Trash2 } from 'lucide-react';
import {
  MAX_LINES_OPTIONS,
  type LogEntry,
  type LogLevel,
} from '../data';
import { CheckField } from './Controls';
import { Dropdown } from './Dropdown';

interface LogsTabProps {
  logs: LogEntry[];
  autoScroll: boolean;
  saveLog: boolean;
  maxLines: string;
  onAutoScroll: (value: boolean) => void;
  onSaveLog: (value: boolean) => void;
  onMaxLines: (value: string) => void;
  onClear: () => void;
  onOpenFolder: () => void;
}

const LEVELS: LogLevel[] = ['INFO', 'SUCCESS', 'WARN', 'ERROR'];

export function LogsTab({
  logs,
  autoScroll,
  saveLog,
  maxLines,
  onAutoScroll,
  onSaveLog,
  onMaxLines,
  onClear,
  onOpenFolder,
}: LogsTabProps) {
  const [filters, setFilters] = useState<Record<LogLevel, boolean>>({
    INFO: true,
    SUCCESS: true,
    WARN: true,
    ERROR: true,
  });
  const [search, setSearch] = useState('');
  const [copied, setCopied] = useState(false);
  const consoleRef = useRef<HTMLDivElement>(null);

  const visible = useMemo(() => {
    const query = search.trim().toLowerCase();
    const limit = Number(maxLines) || 500;
    const filtered = logs.filter(
      (entry) =>
        filters[entry.level] &&
        (!query || entry.message.toLowerCase().includes(query) || entry.time.includes(query)),
    );
    return filtered.slice(-limit);
  }, [logs, filters, search, maxLines]);

  useEffect(() => {
    if (!autoScroll) return;
    const node = consoleRef.current;
    if (node) node.scrollTop = node.scrollHeight;
  }, [visible, autoScroll]);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const copyLogs = async () => {
    const text = visible.map((entry) => `[${entry.time}] ${entry.level} ${entry.message}`).join('\n');
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const area = document.createElement('textarea');
      area.value = text;
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      document.execCommand('copy');
      area.remove();
    }
    setCopied(true);
  };

  return (
    <div className="tab-page tab-page-fill">
      <section className="panel logs-card" aria-label="Log console">
        <div className="logs-toolbar">
          <div className="chip-group" role="group" aria-label="Filter by level">
            {LEVELS.map((level) => (
              <button
                key={level}
                type="button"
                className={`chip chip-${level.toLowerCase()}${filters[level] ? ' is-on' : ''}`}
                aria-pressed={filters[level]}
                onClick={() => setFilters((current) => ({ ...current, [level]: !current[level] }))}
              >
                <span className="chip-dot" aria-hidden="true" />
                {level}
              </button>
            ))}
          </div>

          <div className="logs-actions">
            <div className="search-box">
              <Search size={13} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search logs"
                placeholder="Search…"
                value={search}
                spellCheck={false}
                onChange={(event) => setSearch(event.target.value)}
              />
            </div>
            <button type="button" className="btn btn-ghost" onClick={onClear}>
              <Trash2 size={12} />
              Clear
            </button>
            <button type="button" className="btn btn-ghost" onClick={copyLogs}>
              {copied ? <Check size={12} /> : <Copy size={12} />}
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>
        </div>

        <div className="log-console" ref={consoleRef} role="log" aria-live="polite">
          {visible.length === 0 ? (
            <div className="log-empty">No matching log lines.</div>
          ) : (
            visible.map((entry) => (
              <div key={entry.id} className={`log-line log-${entry.level.toLowerCase()}`}>
                <span className="log-time">[{entry.time}]</span>
                <span className="log-level">{entry.level.padEnd(7, ' ')}</span>
                <span className="log-msg">{entry.message}</span>
              </div>
            ))
          )}
        </div>

        <div className="logs-settings">
          <CheckField checked={saveLog} onChange={onSaveLog} label="Save log" />
          <CheckField checked={autoScroll} onChange={onAutoScroll} label="Auto-scroll" />
          <div className="logs-setting-inline">
            <span>Max</span>
            <Dropdown
              value={maxLines}
              options={MAX_LINES_OPTIONS}
              onChange={onMaxLines}
              ariaLabel="Max lines"
              variant="small"
            />
          </div>
          <span className="count-pill">{visible.length} lines</span>
          <button type="button" className="btn btn-ghost logs-folder-btn" onClick={onOpenFolder}>
            <FolderOpen size={12} />
            Folder
          </button>
        </div>
      </section>
    </div>
  );
}
