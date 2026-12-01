---
title: General
order: 6
icon: preferences-system
summary: Language, the status icon, global shortcuts, resetting every setting, and saving an image of each page.
lead: Settings for the whole app. Ctrl+comma opens this page.
---

{% shot "general", "The General page" %}

{% boxed %}
{% row "Language", "Every language Castrel has a catalog for; type to search. The choice is saved at once and used at the next start: a banner offers Restart, which closes Castrel (saving the settings, and stopping a recording first) and starts it again.", "The system's language" %}
{% row "Show Status Icon", "An icon in the top bar with the recording controls: Start, Pause or Resume and Stop Recording, Take Screenshot, Screenshot of a Region, Show or Hide Camera, Show Castrel and Quit. GNOME shows status icons only with an extension such as AppIndicator support.", "On" %}
{% row "Close to the Status Icon", "While the status icon is shown, closing the window hides it and Castrel keeps running, a recording or broadcast too; the icon's Show Castrel brings the window back. Quit (Ctrl+Q, or the icon's Quit) ends Castrel, asking first while recording.", "On" %}
{% endboxed %}

<h2 id="global-shortcuts">Global Shortcuts</h2>

Shortcuts that work while another app has the keyboard, through the desktop's Global Shortcuts portal. **Set Up…**
opens GNOME's Add Keyboard Shortcuts dialog once, where each trigger can be changed before Add; after that Castrel
binds them silently at every start.

{% boxed %}
{% row "Start or Stop Recording", "Starts a recording, or stops the running one.", "Super+Alt+R" %}
{% row "Pause or Resume", "Pauses or resumes the running recording.", "Super+Alt+P" %}
{% row "Take Screenshot", "Takes a screenshot with the Screenshot page's settings.", "Super+Print" %}
{% row "Change in Settings", "Opens Settings → Apps → Castrel, where GNOME changes or removes them." %}
{% endboxed %}

The group is hidden on desktops without the portal. Castrel installed from a package or Flatpak has the desktop entry
the portal needs; a build run from its folder needs it installed by hand (see [Build](/build/)).

<h2 id="advanced">Advanced</h2>

{% boxed %}
{% row "Reset All Settings at Next Start", "Every setting goes back to its default the next time Castrel starts.", "Off" %}
{% row "Save Page Images", "Shows each sidebar page in turn and saves a picture of it, <code>Castrel-&lt;n&gt;.png</code>, in your Pictures folder, then opens that folder." %}
{% endboxed %}
