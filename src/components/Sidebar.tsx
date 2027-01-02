import {
  Crown,
  Play,
  ScrollText,
  Settings,
  Sprout,
  Webhook,
  Users,
  type LucideIcon,
} from 'lucide-react';
import type { Status, TabId } from '../data';

interface SidebarProps {
  activeTab: TabId;
  status: Status;
  paused?: boolean;
  pendingAlts?: number;
  onSelect: (id: TabId) => void;
}

const NAV_ITEMS: { id: TabId; label: string; icon: LucideIcon }[] = [
  { id: 'main', label: 'Main', icon: Play },
  { id: 'rbc', label: 'RBC', icon: Crown },
  { id: 'planters', label: 'Planters', icon: Sprout },
  { id: 'alts', label: 'Alts', icon: Users },
  { id: 'webhook', label: 'Webhook', icon: Webhook },
  { id: 'logs', label: 'Logs', icon: ScrollText },
  { id: 'settings', label: 'Settings', icon: Settings },
];

const STATUS_LABEL: Record<Status, string> = {
  idle: 'Ready',
  generating: 'Running',
  done: 'Done',
};

export function Sidebar({ activeTab, status, paused = false, pendingAlts = 0, onSelect }: SidebarProps) {
  const dotState = paused ? 'idle' : status;
  const label = paused ? 'Paused' : STATUS_LABEL[status];

  return (
    <nav className="topnav" aria-label="Sections">
      <div className="topnav-tabs">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const active = item.id === activeTab;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-tab${active ? ' is-active' : ''}`}
              aria-current={active ? 'page' : undefined}
              onClick={() => onSelect(item.id)}
            >
              <Icon size={13} strokeWidth={2} />
              <span>{item.label}</span>
              {item.id === 'alts' && pendingAlts > 0 && (
                <span className="nav-badge" aria-label={`${pendingAlts} pending`}>{pendingAlts}</span>
              )}
            </button>
          );
        })}
      </div>

      <div className="topnav-status">
        <span className={`engine-dot status-${dotState}`} aria-hidden="true" />
        <span>{label}</span>
      </div>
    </nav>
  );
}
