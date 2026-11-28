import { Loading } from '../../components/Loading';

/** Something is on its way: the crafting grid and what it waits for. */
export function Spinner({ label }: { label: string }) {
  return <Loading label={label} />;
}
