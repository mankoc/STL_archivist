// The client's Mantine theme: rounded corners throughout — boxes (cards,
// modals, menus) more than fields and buttons.
import {
  ActionIcon,
  Alert,
  Button,
  Card,
  Checkbox,
  createTheme,
  Menu,
  Modal,
  Notification,
  Paper,
  Popover,
  SegmentedControl,
  Tooltip,
} from "@mantine/core";

/** Mantine's defaults for the whole client. */
export const theme = createTheme({
  // Inputs, table highlights, images and anything not listed below.
  defaultRadius: "md",
  // Dark text on the light accents' filled buttons (yellow, lime, orange…), where white
  // falls below a 3:1 contrast (theme.test.ts).
  autoContrast: true,
  components: {
    // Half the pill shape they had: as round as the fields.
    Button: Button.extend({ defaultProps: { radius: "md" } }),
    ActionIcon: ActionIcon.extend({ defaultProps: { radius: "md" } }),
    SegmentedControl: SegmentedControl.extend({ defaultProps: { radius: "md" } }),
    // Square-ish, so that they do not read as radio buttons.
    Checkbox: Checkbox.extend({ defaultProps: { radius: "sm" } }),
    Card: Card.extend({ defaultProps: { radius: "lg" } }),
    Paper: Paper.extend({ defaultProps: { radius: "lg" } }),
    Alert: Alert.extend({ defaultProps: { radius: "lg" } }),
    Modal: Modal.extend({ defaultProps: { radius: "lg" } }),
    // In a small window a menu slides along its button or the pointer to fit, and scrolls when it is
    // higher than the window (less the 5px Mantine keeps free at each edge).
    Menu: Menu.extend({
      defaultProps: { radius: "md", middlewares: { shift: { crossAxis: true } } },
      styles: { dropdown: { maxHeight: "calc(100dvh - 10px)", overflowY: "auto" } },
    }),
    Popover: Popover.extend({ defaultProps: { radius: "md" } }),
    Tooltip: Tooltip.extend({ defaultProps: { radius: "md" } }),
    Notification: Notification.extend({ defaultProps: { radius: "lg" } }),
  },
});
