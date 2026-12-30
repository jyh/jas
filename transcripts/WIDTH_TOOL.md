# Width Tool

> **History.** This is not built. What is asked for and not built is listed in [specification/NOT_BUILT.md](../specification/NOT_BUILT.md); what jas does is in [specification/](../specification/README.md).

We need to revise the following informal text.

The **Width Tool (Shift + W)** is one of the incumbent's most intuitive features. It allows you to transform a uniform path into a dynamic, variable-width stroke without having to expand the path into a shape.

Think of it as a way to "sculpt" your lines, giving them a hand-drawn, calligraphic, or organic feel.

---

## How It Works
Instead of a stroke being a constant weight (e.g., 2pt everywhere), the Width Tool allows you to define specific **Width Points** along a path.

* **Creating Points:** Click and drag away from the path to expand the stroke; drag toward the center to taper it.
* **Adjusting:** You can slide existing width points along the path to change the flow of the "taper."
* **Asymmetry:** Hold **Option (Mac)** or **Alt (Windows)** while dragging a handle to adjust only one side of the stroke. This is perfect for creating shadows or sharp, offset edges.

---

## Key Benefits
Using the Width Tool offers several advantages over traditional methods:

| Feature | Benefit |
| :--- | :--- |
| **Non-Destructive** | The underlying path remains a simple line, making it easy to edit the curve later. |
| **Precision** | Double-clicking a width point opens the **Width Point Edit** dialog for exact numerical input. |
| **Presets** | Once you create a custom width profile, you can save it in the **Stroke Panel** to apply it to other lines instantly. |
| **Organic Look** | It eliminates the "mechanical" look of digital vectors by mimicking pressure-sensitive tablet strokes. |

---

## Pro Tips for Efficiency
* **Copying Points:** Hold **Option/Alt** and drag an existing width point to duplicate it further down the path.
* **Deleting:** Simply select a width point and hit **Delete** to return that section to the default stroke weight.
* **Cleaning Up:** If your variable stroke looks "pinched," try adding fewer width points. Often, two or three points are enough to create a complex, elegant taper.

> **Note:** If you need to apply gradients or complex effects to the *fill* of your custom stroke, you will eventually need to go to **Object > Expand Appearance**, which converts the variable stroke into a filled shape.

What kind of project are you working on—are you looking to create a specific illustration style or just exploring the toolset?
