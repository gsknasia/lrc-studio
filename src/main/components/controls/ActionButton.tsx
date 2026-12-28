import type { ButtonHTMLAttributes } from "react";
import type { LucideIcon } from "lucide-react";

type ActionProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  icon: LucideIcon;
  label: string;
};

export function ActionButton({ icon: Icon, label, className = "", ...props }: ActionProps) {
  return (
    <button type="button" className={`btn adaptive-action ${className}`}
      title={label} aria-label={label} {...props}>
      <Icon size={15} aria-hidden />
      <span>{label}</span>
    </button>
  );
}
