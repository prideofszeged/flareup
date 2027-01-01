import React, { type ElementType } from 'react';
import { jsx } from 'react/jsx-runtime';

// React owns the entire subtree, including elements supplied as named props.
// Invoking a third-party function component from the commit phase breaks hooks.
export const createSlottedComponent = (name: string, slots: string[]) => {
	const ComponentFactory = (props: Record<string, unknown> & { children?: React.ReactNode }) => {
		// Untouched useForm fields arrive as null. Omit their value so
		// uncontrolled inputs can initialize from the extension's defaults.
		if (name.startsWith('Form.') && 'value' in props && props.value == null) {
			props = { ...props };
			delete props.value;
		}
		const { children, ...values } = props;
		const accessories = [];
		for (const [key, value] of Object.entries(values)) {
			if (React.isValidElement(value) || (slots.includes(key) && Array.isArray(value))) {
				accessories.push(jsx('_AccessorySlot' as ElementType, { name: key, children: value }, key));
				delete values[key];
			}
		}
		if (!accessories.length) return jsx(name as ElementType, props);
		return jsx(name as ElementType, {
			...values,
			children: [...React.Children.toArray(children), ...accessories]
		});
	};
	ComponentFactory.displayName = name;
	return ComponentFactory;
};
export const createWrapperComponent = (name: string) => createSlottedComponent(name, []);
export const createAccessorySlot = () => createWrapperComponent('_AccessorySlot');
