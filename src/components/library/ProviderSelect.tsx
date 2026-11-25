import { useEffect, useState } from 'react';
import { KeyRound, Globe } from 'lucide-react';
import type { ProviderInfo } from '../../types';
import { api } from '../../api';

interface ProviderSelectProps {
  value: string;
  onChange: (provider: string) => void;
  className?: string;
}

export function ProviderSelect({ value, onChange, className = '' }: ProviderSelectProps) {
  const [providers, setProviders] = useState<ProviderInfo[]>([]);

  useEffect(() => {
    api.metadata
      .listProviders()
      .then(setProviders)
      .catch(() => setProviders([]));
  }, []);

  const current = providers.find((p) => p.id === value);

  return (
    <div className={`flex flex-col gap-1 ${className}`}>
      <label className="text-xs font-medium text-zinc-400 uppercase tracking-wide">
        Metadata Provider
      </label>
      <div className="flex gap-2 items-center">
        <select
          className="flex-1 rounded-lg bg-zinc-800 border border-zinc-600 px-3 py-2 text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-violet-500/70"
          value={value}
          onChange={(e) => onChange(e.target.value)}
        >
          {providers.map((p) => (
            <option key={p.id} value={p.id}>
              {p.label} {p.requires_api_key ? '(needs API key)' : ''}
            </option>
          ))}
          {providers.length === 0 && <option value={value}>{value}</option>}
        </select>

        {current && (
          <span
            className={`flex items-center gap-1 text-xs px-2 py-1 rounded-lg shrink-0 ${
              current.requires_api_key
                ? 'bg-amber-600/20 text-amber-300 border border-amber-700/40'
                : 'bg-emerald-600/20 text-emerald-300 border border-emerald-700/40'
            }`}
            title={current.description}
          >
            {current.requires_api_key ? <KeyRound size={11} /> : <Globe size={11} />}
            {current.requires_api_key ? 'API key' : 'No key'}
          </span>
        )}
      </div>
      {current?.description && (
        <p className="text-xs text-zinc-500">{current.description}</p>
      )}
    </div>
  );
}
