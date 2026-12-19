import type { HealthResponse } from "@murmur/protocol";

const API_URL = import.meta.env.VITE_API_URL ?? "http://127.0.0.1:8080";

export async function fetchHealth(): Promise<HealthResponse> {
  const response = await fetch(`${API_URL}/health`);
  if (!response.ok) throw new Error(`Health check failed with status ${response.status}`);
  return (await response.json()) as HealthResponse;
}
