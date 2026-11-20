import policy from "../../source-policy.json";

interface SourcePolicyTable {
  hosts: Record<string, string[]>;
  headers: Record<string, Record<string, string>>;
}

const table = policy as SourcePolicyTable;

export interface SourcePolicyEntry {
  hosts: string[];
  headers: Record<string, string>;
}

/// The single host allowlist and request-header policy shared with the native cover fetch in
/// `src/covers.rs`. A source without hosts is not proxied.
export function sourcePolicy(source: string): SourcePolicyEntry | null {
  const hosts = table.hosts[source];
  if (!hosts || hosts.length === 0) return null;
  return { hosts, headers: table.headers[source] ?? {} };
}
