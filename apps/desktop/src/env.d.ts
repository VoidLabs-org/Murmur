interface ImportMetaEnv {
  readonly VITE_API_URL?: string;
  readonly VITE_GATEWAY_URL?: string;
  /** "on" shows presence and the member list before the backend has them. See features.ts. */
  readonly VITE_PRESENCE?: string;
}
