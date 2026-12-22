import {expect,test} from "@playwright/test";

test("clicking highlighted Settings continues the tour inside Providers",async({page})=>{
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  const settingsButton=page.locator(".settings-toggle");
  await settingsButton.click();
  const settings=page.getByRole("dialog",{name:"Settings"});
  await settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"General"}).click();
  await settings.getByRole("button",{name:"Replay the app tour"}).click();
  const tooltip=page.locator(".react-joyride__tooltip");
  await expect(tooltip).toContainText("Departments");
  await tooltip.getByRole("button",{name:/Next/}).click();
  await expect(tooltip).toContainText("Open Settings");
  await settingsButton.click();
  await expect(settings).toBeVisible();
  await expect(settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"Providers"})).toHaveAttribute("aria-current","page");
  await expect(settings.locator(".react-joyride__tooltip")).toContainText("Enable a provider");
  await settings.locator(".react-joyride__tooltip").getByRole("button",{name:/Skip tour/}).click();
  await expect(settings).toBeHidden();
});
