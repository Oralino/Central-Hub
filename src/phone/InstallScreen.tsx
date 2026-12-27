// Shown after pairing in a browser, and when a paired phone scans the PC's code again (T-192): puts
// Central on the home screen. A page can't do that by itself, so it is one tap in Chrome and a menu
// step elsewhere. An iPhone gets its steps before pairing instead (PairScreen).
import { useState } from "react";
import { Button, Card, Icon } from "../ui";
import { install, useInstallOffer } from "./install";

export function InstallScreen({ onClose }: { onClose: () => void }) {
  const offer = useInstallOffer();
  const [installed, setInstalled] = useState(false);
  const firefox = /Firefox/.test(navigator.userAgent);
  const steps = [
    "Open the browser's menu (three dots)",
    firefox ? "Tap Add app to home screen" : "Tap Add to Home screen or Install app",
    "Open Central from your home screen",
  ];

  return (
    <div className="flex min-h-full flex-col gap-4 px-4 pt-10 pb-8">
      <div className="flex flex-col gap-1">
        <h1 className="text-xl font-semibold text-text">
          {installed ? "Central is on its way" : "Add Central to your home screen"}
        </h1>
        <p className="text-sm text-text-muted">
          {installed
            ? "Open it from your home screen in a moment. You can close this page."
            : "It opens like an app, full screen, and can send you notifications."}
        </p>
      </div>
      <Card className="flex flex-col gap-3 p-4 text-sm">
        <p className="flex items-center gap-2 text-success">
          <Icon name="check" size={16} className="shrink-0" />
          This phone is paired
        </p>
        {!offer && !installed && (
          <ol className="flex list-decimal flex-col gap-2 pl-5 text-text-secondary">
            {steps.map((step) => (
              <li key={step}>{step}</li>
            ))}
          </ol>
        )}
      </Card>
      <div className="mt-auto flex flex-col gap-2.5">
        {offer && (
          <Button
            variant="primary"
            size="touch"
            icon="download"
            className="w-full justify-center"
            onClick={() => void install(offer).then(setInstalled, () => {})}
          >
            Install Central
          </Button>
        )}
        <Button size="touch" className="w-full justify-center" onClick={onClose}>
          {installed ? "Use it here" : "Not now"}
        </Button>
      </div>
    </div>
  );
}
