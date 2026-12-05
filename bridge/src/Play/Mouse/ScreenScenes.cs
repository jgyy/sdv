// Scenes on a menu already up (a question, a shop, a letter, a counter's screen): the pointer goes to the button or the
// slot the action is about, clicks, and the action does what the click does.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Menus;

namespace SdvBotBridge
{
    internal static partial class Scenes
    {
        private static IEnumerable<Beat> OnScreen(string action, JObject body)
        {
            var menu = Game1.activeClickableMenu;
            if (menu == null)
                return null;
            switch (action)
            {
                case "answer": return Answer(body, menu as DialogueBox);
                case "buy": return Shop(body, menu as ShopMenu);
                case "grab_all": return GrabAll(body, menu as ItemGrabMenu);
                case "crack_geode": return Geode(body, menu as GeodeMenu);
                case "level_up": return Profession(body, menu as LevelUpMenu);
                case "bundle_deposit":
                    return menu is JunimoNoteMenu note ? Clicks(body, note.bundles.Where(b => !b.complete).Take(6).Cast<ClickableComponent>().ToList()) : null;
                case "office_donate":
                    return menu is FieldOfficeMenu office ? Clicks(body, office.pieceHolders.Where(c => c.item == null).Take(4).Cast<ClickableComponent>().ToList()) : null;
                case "joja_buy":
                    return menu is JojaCDMenu form ? Press(body, form.checkboxes.FirstOrDefault(c => c.name == Util.Int(body, "button", -1).ToString())) : null;
                case "mastery_claim": return menu is MasteryTrackerMenu mastery ? Press(body, mastery.mainButton) : null;
                case "number": return menu is NumberSelectionMenu number ? Press(body, number.okButton) : null;
                case "menu_ok":
                    return Press(body, menu switch
                    {
                        ShippingMenu s => s.okButton,
                        LevelUpMenu l => l.okButton,
                        NamingMenu n => n.doneNamingButton,
                        _ => menu.upperRightCloseButton,
                    });
                case "menu_click":
                    if (menu is DialogueBox talk)
                        return talk.transitioning ? null : ClickThenRun(body, Corner(talk));
                    return menu is PrizeTicketMenu prize ? Press(body, prize.mainButton)
                        : ClickThenRun(body, Ui(new Rectangle(menu.xPositionOnScreen, menu.yPositionOnScreen, menu.width, menu.height)));
                case "menu_close":
                    if (menu is DialogueBox box)
                        return ClickThenRun(body, Corner(box), false, 260);
                    return menu.upperRightCloseButton != null ? Press(body, menu.upperRightCloseButton)
                        : ClickThenRun(body, Ui(new Rectangle(menu.xPositionOnScreen + menu.width - 64, menu.yPositionOnScreen + menu.height - 64, 48, 48)), false, 260);
                default: return null;
            }
        }

        /// <summary>Where a player clicks to carry a conversation on.</summary>
        private static Func<Vector2> Corner(DialogueBox box) => () => new Vector2(box.x + box.width - 72, box.y + box.height - 56) * Game1.options.uiScale;

        private static IEnumerable<Beat> Press(JObject body, ClickableComponent button) => button == null ? null : ClickThenRun(body, Ui(button));

        private static IEnumerable<Beat> Clicks(JObject body, List<ClickableComponent> buttons)
        {
            foreach (var button in buttons)
                foreach (var b in Click(Ui(button), false, 260))
                    yield return b;
            Show.Result = Show.Run(body);
        }

        private static IEnumerable<Beat> Answer(JObject body, DialogueBox box)
        {
            if (box == null || !box.isQuestion || box.responses == null || box.transitioning)
                return null;
            int i = Array.FindIndex(box.responses, r => r.responseKey == Util.Str(body, "key"));
            return i < 0 ? null : Pointed(body, box, i);
        }

        private static IEnumerable<Beat> Pointed(JObject body, DialogueBox box, int i)
        {
            var at = box.responseCC != null && i < box.responseCC.Count ? Ui(box.responseCC[i]) : Corner(box);
            yield return Beat.Glide(at);
            box.selectedResponse = i;
            // (a moment on the answer, so it is seen to be chosen)
            yield return Beat.Wait(160);
            foreach (var b in ClickThenRun(body, at))
                yield return b;
        }

        private static IEnumerable<Beat> Profession(JObject body, LevelUpMenu menu)
        {
            if (menu == null || !menu.isProfessionChooser)
                return null;
            var offered = ModEntry.Instance.Helper.Reflection.GetField<List<int>>(menu, "professionsToChoose").GetValue();
            int i = offered?.IndexOf(Util.Int(body, "profession", -1)) ?? -1;
            return i < 0 ? null : Press(body, i == 0 ? menu.leftProfession : menu.rightProfession);
        }

        /// <summary>The list scrolled to the thing, which is then clicked (once for each, up to a few).</summary>
        private static IEnumerable<Beat> Shop(JObject body, ShopMenu shop)
        {
            if (shop == null)
                return null;
            string id = Util.Str(body, "id"), name = Util.Str(body, "name");
            bool recipe = Util.Bool(body, "recipe");
            // (found as Menus.Buy finds it)
            var item = shop.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(id) && s.QualifiedItemId == id && s.IsRecipe == recipe)
                       ?? shop.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(id) && s.QualifiedItemId == id)
                       ?? shop.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(name) && (string.Equals(s.Name, name, StringComparison.OrdinalIgnoreCase) || string.Equals(s.DisplayName, name, StringComparison.OrdinalIgnoreCase)));
            return item == null ? null : BuyIt(body, shop, shop.forSale.IndexOf(item));
        }

        private static IEnumerable<Beat> BuyIt(JObject body, ShopMenu shop, int index)
        {
            int shown = shop.forSaleButtons.Count;
            while (Game1.activeClickableMenu == shop && (index < shop.currentItemIndex || index >= shop.currentItemIndex + shown))
            {
                int was = shop.currentItemIndex;
                bool down = index > was;
                var arrow = down ? shop.downArrow : shop.upArrow;
                if (arrow != null)
                    yield return Beat.Glide(Ui(arrow), 260);
                shop.receiveScrollWheelAction(down ? -1 : 1);
                if (shop.currentItemIndex == was)
                    break;
                yield return Beat.Wait(45);
            }
            int row = index - shop.currentItemIndex;
            if (row >= 0 && row < shown)
            {
                int clicks = Math.Clamp(Util.Int(body, "count", 1), 1, 4);
                for (int i = 0; i < clicks; i++)
                    foreach (var b in Click(Ui(shop.forSaleButtons[row])))
                        yield return b;
            }
            Show.Result = Show.Run(body);
            yield return Beat.Wait(150);
        }

        private static IEnumerable<Beat> GrabAll(JObject body, ItemGrabMenu menu)
        {
            var items = menu?.ItemsToGrabMenu?.actualInventory;
            if (items == null)
                return null;
            var full = Enumerable.Range(0, items.Count).Where(i => items[i] != null)
                .Select(i => Slot(menu.ItemsToGrabMenu, i)).Where(c => c != null).Take(12).ToList();
            return Clicks(body, full);
        }

        private static IEnumerable<Beat> Geode(JObject body, GeodeMenu menu)
        {
            if (menu == null || menu.geodeAnimationTimer > 0)
                return null;
            var buttons = new List<ClickableComponent>();
            if (menu.heldItem == null && Slot(menu.inventory, Util.Int(body, "slot", -1)) is ClickableComponent geode)
                buttons.Add(geode);
            buttons.Add(menu.geodeSpot);
            return Clicks(body, buttons);
        }
    }
}
