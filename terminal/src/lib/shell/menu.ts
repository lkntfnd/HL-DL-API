export interface MenuItem<T extends string> {
  id: T;
  label: string;
  detail?: string;
  disabled?: boolean;
}
