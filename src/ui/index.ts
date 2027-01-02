// Central UI kit (T-021). Build screens from these; rules in brain/design/UI-RULES.md,
// specs in brain/design/COMPONENTS.md.
export { Icon, ICON_NAMES, type IconName } from "./icons";
export { Button, Kbd, buttonClass, type ButtonProps, type ButtonVariant } from "./Button";
export { Spinner } from "./Spinner";
export {
  exactText,
  Field,
  FormField,
  inputClass,
  textareaClass,
  type FieldControlProps,
  type FieldProps,
} from "./Field";
export { Callout } from "./Callout";
export { GatePrompt, GateStepper, type GateStepItem, type GateStepState } from "./GatePrompt";
export { Checkbox, Switch, Toggle } from "./Switch";
export { Segmented } from "./Segmented";
export { Slider } from "./Slider";
export { TabStrip, type TabItem } from "./TabStrip";
export { Tabs, type TabsItem } from "./Tabs";
export { PanelBlock, PanelBox } from "./PanelBox";
export { Rail, RAIL_WIDTH, RailButton, ShareRing } from "./Rail";
export { ListRow } from "./ListRow";
export { Chip } from "./Chip";
export { AttachChip } from "./AttachChip";
export { Suggest, type SuggestGroup, type SuggestItem } from "./Suggest";
export { Badge, Delta, type Tone } from "./Badge";
export { StatusDot, STATUS_LABEL, type Status } from "./StatusDot";
export { ProviderChip, ProviderLogo, ProviderMark } from "./ProviderMark";
export { providerName, toProvider, type Provider } from "../lib/providers";
export { Meter } from "./Meter";
export { StackedArea, type AreaSeries, type AreaTone } from "./StackedArea";
export { QuotaRing } from "./QuotaRing";
export { UsageDial } from "./UsageDial";
export { SectionHeader } from "./SectionHeader";
export { StatCard } from "./StatCard";
export { Sparkline, SparkBars } from "./Sparkline";
export { HighlightBars, type HighlightBar } from "./HighlightBars";
export { PaceBar } from "./PaceBar";
export { Announcer } from "./Announcer";
export { Answer, type AnswerTone } from "./Answer";
export { ExpandRow } from "./ExpandRow";
export { ShareRow } from "./ShareRow";
export { Heatmap, heatStep } from "./Heatmap";
export { Tooltip, TooltipRow, TooltipTitle } from "./Tooltip";
export { NavItem } from "./NavItem";
export { ConfirmDialog, Dialog } from "./Dialog";
export { EmptyState } from "./EmptyState";
export { MenuFlyout } from "./MenuFlyout";
export {
  Menu,
  MenuButton,
  MenuGroup,
  MenuItem,
  MenuSwitch,
  MenuNote,
  MenuSeparator,
  useMenuClose,
  type MenuTriggerProps,
} from "./Menu";
export { Card } from "./Card";
export { Disclosure } from "./Disclosure";
export { FileCard } from "./FileCard";
export { TableFrame, Td, Th } from "./TableFrame";
export { Chart } from "./Chart";
export { LedgerRow } from "./Inspector";
export { ToastProvider, useToast, type ToastOptions } from "./Toast";
export { LogoMark, Wordmark } from "./Logo";
export { Markdown } from "./Markdown";
export { MascotAvatar, creatureFor, type Creature } from "./Mascot";
export { Thought } from "./Thought";
export { WorkLine } from "./WorkLine";
export { QuestionCard, answerFor, type QuestionItem } from "./QuestionCard";
export { FindBar } from "./FindBar";
export { SelectionAction, SelectionBar } from "./SelectionBar";
export { ImageViewer } from "./ImageViewer";
export { QrCode, type QrCodeProps } from "./QrCode";
export { Palette, type PaletteGroup, type PaletteItem } from "./Palette";
