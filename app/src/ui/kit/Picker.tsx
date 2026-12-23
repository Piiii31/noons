import { Select } from "@base-ui/react/select";
import type { ReactNode } from "react";
import { Check, ChevronDown } from "../icons";
import { useLayer } from "./layer";

export interface PickerOption {
  value: string;
  label: string;
  /** A second line, saying what choosing it means. */
  about?: string;
  art?: ReactNode;
}

/**
 * What a choice in the list says. The list reports null when nothing is chosen, and turning that
 * into text would write the word "null" into a step as its model. Nothing chosen is no change.
 */
export const picked = (value: unknown): string | null => (typeof value === "string" ? value : null);

/** One of several, from a list that has room for a picture and a line of words.
 *  `nokey` keeps the canvas from taking Delete and Backspace typed into it. */
export function Picker(props: {
  label: string;
  value: string;
  options: PickerOption[];
  onChange: (value: string) => void;
  /** Said before the choice while the list is closed, where nothing else names it. */
  prefix?: string;
}) {
  const layer = useLayer();
  const chosen = props.options.find((option) => option.value === props.value);

  return (
    <Select.Root
      value={props.value}
      onValueChange={(value) => {
        const next = picked(value);
        if (next !== null) props.onChange(next);
      }}
    >
      <Select.Trigger className="picker nokey" aria-label={props.label}>
        {chosen?.art}
        <Select.Value className="picker-value">{() => `${props.prefix ?? ""}${chosen?.label ?? props.value}`}</Select.Value>
        <Select.Icon className="picker-arrow">
          <ChevronDown size={18} aria-hidden="true" />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal container={layer.container}>
        <Select.Positioner
          className="layer"
          sideOffset={6}
          alignItemWithTrigger={false}
          positionMethod={layer.positionMethod}
        >
          <Select.Popup className="picker-popup nokey">
            {props.options.map((option) => (
              <Select.Item key={option.value} value={option.value} className="picker-item">
                {option.art}
                <span className="min-w-0 flex-1">
                  <Select.ItemText className="picker-name">{option.label}</Select.ItemText>
                  {option.about && <span className="hint block">{option.about}</span>}
                </span>
                <Select.ItemIndicator className="picker-check">
                  <Check size={16} aria-hidden="true" />
                </Select.ItemIndicator>
              </Select.Item>
            ))}
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}
