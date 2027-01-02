using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace SbWinUi;

/// <summary>The field over an artboard's name on the canvas (<see cref="NameFieldWire"/>).</summary>
public sealed partial class MainWindow
{
    private TextBox? _nameBox;
    private NameFieldWire.Field? _nameField;

    /// <summary>The engine's answer after something has changed: open the field, keep it over the name, or take it away.</summary>
    private void ShowNameField(string json)
    {
        var field = NameFieldWire.Read(json);
        if (field is null || !field.Same(_nameField)) { CloseNameField(); }
        if (field is null) { return; }
        _nameField = field;
        if (_nameBox is null)
        {
            var box = new TextBox
            {
                Text = field.Name,
                // As the web's: black on white, whatever the appearance.
                RequestedTheme = ElementTheme.Light,
                HorizontalAlignment = HorizontalAlignment.Left,
                VerticalAlignment = VerticalAlignment.Top,
                MinWidth = 0, MinHeight = 0,
                Padding = new Thickness(2, 0, 2, 0),
                BorderThickness = new Thickness(1),
            };
            _nameBox = box;
            AutomationProperties.SetAutomationId(box, "artboard_name_field");
            AutomationProperties.SetName(box, "Artboard name");
            box.KeyDown += (_, e) =>
            {
                if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; LeaveNameField(box.Text); CanvasFocus.Focus(FocusState.Programmatic); }
                else if (e.Key == Windows.System.VirtualKey.Escape) { e.Handled = true; LeaveNameField(null); CanvasFocus.Focus(FocusState.Programmatic); }
            };
            box.LostFocus += (_, _) => { if (_nameBox == box) { LeaveNameField(box.Text); } };
            box.Loaded += (_, _) => { box.Focus(FocusState.Programmatic); box.SelectAll(); };
            // Above the surface and whatever lies on it, in the same place.
            _hitShieldCursorHost.Children.Add(box);
        }
        (_nameBox.FontSize, _nameBox.Width, _nameBox.Height) = (field.Size, field.Width + 6, field.Height);
        _nameBox.Margin = new Thickness(Canvas.Margin.Left + field.Left - 3, Canvas.Margin.Top + field.Bottom - field.Height, 0, 0);
    }

    /// <summary>Enter, a press elsewhere (the text becomes the name) or Escape (null: all stays).</summary>
    private void LeaveNameField(string? text)
    {
        if (_nameField is not { } field) { return; }
        CloseNameField();
        _canvas.MenuAction(new MenuActionCmd { Action = text is null ? "cancel_artboard_rename" : "confirm_artboard_rename", Whole = NameFieldWire.Left(field.Id, text) });
    }

    private void CloseNameField()
    {
        var box = _nameBox;
        (_nameBox, _nameField) = (null, null);
        if (box is not null) { _hitShieldCursorHost.Children.Remove(box); }
    }
}
