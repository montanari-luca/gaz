import { DotGrid } from "ardia/widgets";

export default function Backdrop() {
  return (
    <div class="relative size-full bg-note">
      <DotGrid class="absolute inset-x-0 bottom-0 top-[41px]" />
    </div>
  );
}
