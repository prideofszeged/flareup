import { createWrapperComponent, createSlottedComponent } from '../utils';

const Form = createSlottedComponent('Form', ['searchBarAccessory', 'actions']);

const FormTextField = createWrapperComponent('Form.TextField');
type DateProps = {
	type?: string;
	defaultValue?: Date;
	value?: Date;
	min?: Date;
	max?: Date;
	onChange?: (value: Date | null) => void;
};
function DatePicker({
	type = 'date',
	defaultValue,
	value,
	min,
	max,
	onChange,
	...props
}: DateProps) {
	const format = (d?: Date) =>
		d
			? new Date(d.getTime() - d.getTimezoneOffset() * 60000)
					.toISOString()
					.slice(0, type === 'date' ? 10 : 16)
			: undefined;
	return FormTextField({
		...props,
		inputType: type,
		defaultValue: format(defaultValue),
		value: format(value),
		min: format(min),
		max: format(max),
		onChange: (text: string) => onChange?.(parseDate(text))
	});
}
function parseDate(text: string) {
	if (!text) return null;
	const d = new Date(text.length === 10 ? text + 'T00:00' : text);
	return Number.isNaN(d.getTime()) ? null : d;
}
Object.assign(DatePicker, { Type: { Date: 'date', DateTime: 'datetime-local' } });
export function decodeFormValues(values: Record<string, unknown>) {
	return Object.fromEntries(
		Object.entries(values).map(([key, value]) => [
			key,
			value &&
			typeof value === 'object' &&
			'localDate' in value &&
			typeof value.localDate === 'string'
				? parseDate(value.localDate)
				: value
		])
	);
}
const FormTextArea = createWrapperComponent('Form.TextArea');

const FormDropdown = createWrapperComponent('Form.Dropdown');
const FormDropdownItem = createWrapperComponent('Form.Dropdown.Item');
const FormDropdownSection = createWrapperComponent('Form.Dropdown.Section');

const FormLinkAccessory = createWrapperComponent('Form.LinkAccessory');

Object.assign(FormDropdown, {
	Item: FormDropdownItem,
	Section: FormDropdownSection
});

const FormDescription = createWrapperComponent('Form.Description');

Object.assign(Form, {
	Checkbox: createWrapperComponent('Form.Checkbox'),
	Separator: createWrapperComponent('Form.Separator'),
	DatePicker,
	Dropdown: FormDropdown,
	TextField: FormTextField,
	TextArea: FormTextArea,
	Description: FormDescription,
	LinkAccessory: FormLinkAccessory
});

export { Form };
