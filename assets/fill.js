// Called once by the host after the user picks a saved login. Do not retain
// credentials in page globals, inject event listeners or submit the form.
((origin, user, password) => {
    'use strict';
    try {
        if (window !== window.top || !window.isSecureContext || location.protocol !== 'https:' ||
            location.origin !== origin || window.origin !== origin) {
            return 'Webbplatsen stämmer inte med den sparade inloggningen.';
        }
        const page = new URL(location.href);
        if (page.username || page.password) return 'Öppna sidan utan inloggningsuppgifter i adressen.';

        const visible = field => {
            if (field.closest('[hidden], [inert], [aria-hidden="true"]') ||
                !field.checkVisibility({checkOpacity: true, checkVisibilityCSS: true})) return false;
            const {x, y, width, height} = field.getBoundingClientRect();
            return width >= 8 && height >= 8 &&
                document.elementFromPoint(x + width / 2, y + height / 2) === field;
        };
        const editable = field => !field.readOnly && !field.matches(':disabled, [aria-disabled="true"]');
        const inputs = Array.from(document.querySelectorAll('input'));
        const passwords = inputs.filter(field => field.type === 'password' && visible(field));
        if (passwords.length !== 1 || !editable(passwords[0])) {
            return 'Visa ett enda redigerbart lösenordsfält på sidan.';
        }
        const field = passwords[0];
        const form = field.form;
        const section = field.closest('[role="form"], [role="dialog"], main, section') || document;
        const related = input => input.form === form && (form || section.contains(input));
        const attr = (el, name) => Element.prototype.getAttribute.call(el, name) || '';
        const describe = el => ['id', 'name', 'autocomplete', 'aria-label', 'placeholder']
            .map(key => attr(el, key)).join(' ');
        const signup = /(?:new|confirm|repeat|reset|change|create)[\s_-]*(?:pass|pwd)|sign[\s_-]*up|register|create[\s_-]*account|registrera|skapa konto|(?:nytt|upprepa|bekräfta|byt) lösenord/i;
        const notLogin = 'Inloggningar fylls inte i vid registrering eller lösenordsbyte.';
        if (signup.test(describe(field)) || Array.from(field.labels || []).some(label => signup.test(label.textContent))) {
            return notLogin;
        }
        if (!form) {
            const panel = section === document ? field.parentElement : section;
            if (signup.test(describe(panel)) || Array.from(panel.querySelectorAll('button'))
                .some(el => !el.form && visible(el) && signup.test(el.textContent))) return notLogin;
        } else {
            if (signup.test(describe(form) + ' ' + attr(form, 'action')) ||
                inputs.some(el => el !== field && related(el) && el.type === 'password')) return notLogin;
            const safeAction = action => {
                const url = new URL(action || location.href, document.baseURI);
                return url.protocol === 'https:' && url.origin === origin && !url.username && !url.password;
            };
            const unsafeTarget = 'Formuläret kan skicka uppgifter till en annan webbplats.';
            const unsafeMethod = 'Inloggningsformuläret måste använda POST för att skydda lösenordet.';
            if (attr(form, 'method').toLowerCase() !== 'post') return unsafeMethod;
            if (!safeAction(attr(form, 'action'))) return unsafeTarget;
            // Controls outside the form can reference it by id and override
            // the action or method, even if a different button looks primary.
            for (const button of document.querySelectorAll('button, input')) {
                if (button.form !== form || !['submit', 'image'].includes(button.type)) continue;
                if (button.hasAttribute('formmethod') && attr(button, 'formmethod').toLowerCase() !== 'post') return unsafeMethod;
                if (button.hasAttribute('formaction') && !safeAction(attr(button, 'formaction'))) return unsafeTarget;
                if (signup.test(button.textContent + ' ' + button.value)) return notLogin;
            }
        }

        const candidates = inputs.filter(el => related(el) && ['email', 'text', 'tel'].includes(el.type) &&
            !/one-time-code|captcha|\botp\b/i.test(describe(el)) && visible(el));
        const named = candidates.filter(el => el.type === 'email' ||
            /user|login|e-?mail|användar|e-post/i.test(describe(el)));
        const account = named.length === 1 ? named[0] : candidates.length === 1 &&
            (form || field.parentElement === candidates[0].parentElement) ? candidates[0] : null;
        if (user && candidates.length && (!account || (!editable(account) && account.value !== user))) {
            return 'Det går inte att välja rätt användarnamnsfält.';
        }

        // Use the native setter for controlled inputs. Populate both fields
        // before any page listener can react to an input or change event.
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        const fields = [field];
        if (user && account && editable(account)) {
            set.call(account, user);
            fields.unshift(account);
        }
        set.call(field, password);
        for (const el of fields) {
            el.dispatchEvent(new Event('input', {bubbles: true}));
            el.dispatchEvent(new Event('change', {bubbles: true}));
        }
        return '';
    } catch {
        return 'Det gick inte att fylla i inloggningen på sidan.';
    }
})
